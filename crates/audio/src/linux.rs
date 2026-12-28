//! PulseAudio(리눅스의 소리 서버. 우분투는 PipeWire가 같은 방식으로 받는다)의 녹음 프로그램
//! `parec`을 실행해 컴퓨터 소리와 마이크를 받는다.

use std::io::Read;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::{AudioError, AudioSource, CHANNELS, Chunk, RATE};

/// 한 조각의 길이(10ms)에 해당하는 바이트 수.
const BLOCK: usize = (RATE as usize / 100) * CHANNELS as usize * 2;
/// 가져가지 않은 조각을 이보다 많이 쌓지 않는다(약 1분).
const KEPT_CHUNKS: usize = 6000;
/// 조각의 시각이 도착 시각과 이보다 벌어지면 도착 시각에 다시 맞춘다.
const DRIFT: Duration = Duration::from_millis(200);

#[derive(Default)]
struct Slot {
    chunks: Vec<Chunk>,
    error: Option<String>,
}

fn lock(shared: &Mutex<Slot>) -> MutexGuard<'_, Slot> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

struct Recording {
    shared: Arc<Mutex<Slot>>,
    child: Child,
    thread: Option<JoinHandle<()>>,
}

impl Drop for Recording {
    fn drop(&mut self) {
        // 프로그램을 끝내면 읽던 스레드가 깨어난다. 이미 끝났으면 실패해도 된다.
        let _ = self.child.kill();
        let _ = self.child.wait();
        if let Some(thread) = self.thread.take()
            && thread.join().is_err()
        {
            eprintln!("소리 녹음 스레드가 비정상으로 끝났습니다");
        }
    }
}

impl AudioSource for Recording {
    fn drain(&mut self) -> Result<Vec<Chunk>, AudioError> {
        let mut slot = lock(&self.shared);
        if slot.chunks.is_empty()
            && let Some(error) = &slot.error
        {
            return Err(AudioError::Failed(error.clone()));
        }
        Ok(std::mem::take(&mut slot.chunks))
    }
}

/// 왼쪽·오른쪽이 번갈아 놓인 16비트 표본으로 바꾼다.
fn samples(bytes: &[u8]) -> Vec<i16> {
    bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&b| i16::from_le_bytes(b))
        .collect()
}

fn start(device: &str) -> Result<Box<dyn AudioSource>, AudioError> {
    let mut child = Command::new("parec")
        .args(["--raw", "--format=s16le", "--latency-msec=20"])
        .arg(format!("--rate={RATE}"))
        .arg(format!("--channels={CHANNELS}"))
        .arg(format!("--device={device}"))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| {
            AudioError::Failed(format!(
                "parec을 실행하지 못했습니다(pulseaudio-utils 필요): {e}"
            ))
        })?;
    let Some(mut output) = child.stdout.take() else {
        return Err(AudioError::Failed("녹음 출력을 열지 못했습니다".to_owned()));
    };
    // 장치가 없으면 바로 끝난다.
    thread::sleep(Duration::from_millis(150));
    if let Ok(Some(status)) = child.try_wait() {
        return Err(AudioError::Failed(format!(
            "소리 장치를 열지 못했습니다({status})"
        )));
    }
    let shared = Arc::new(Mutex::new(Slot::default()));
    let own = Arc::clone(&shared);
    let thread = thread::Builder::new()
        .name("sound".to_owned())
        .spawn(move || {
            let length = Duration::from_millis(10);
            let mut block = vec![0u8; BLOCK];
            let mut next: Option<Instant> = None;
            while output.read_exact(&mut block).is_ok() {
                let now = Instant::now();
                let arrived = now.checked_sub(length).unwrap_or(now);
                // 도착 시각은 들쭉날쭉하므로 이어지는 조각은 길이만큼 뒤에 놓는다.
                let at = next
                    .filter(|&n| {
                        n.saturating_duration_since(arrived) < DRIFT
                            && arrived.saturating_duration_since(n) < DRIFT
                    })
                    .unwrap_or(arrived);
                next = Some(at + length);
                let mut slot = lock(&own);
                if slot.chunks.len() < KEPT_CHUNKS {
                    slot.chunks.push(Chunk {
                        start: at,
                        samples: samples(&block),
                    });
                }
            }
            lock(&own).error = Some("소리 녹음이 끊겼습니다".to_owned());
        })
        .map_err(|e| AudioError::Failed(e.to_string()))?;
    Ok(Box::new(Recording {
        shared,
        child,
        thread: Some(thread),
    }))
}

pub(crate) fn start_system() -> Result<Box<dyn AudioSource>, AudioError> {
    start("@DEFAULT_MONITOR@")
}

pub(crate) fn start_microphone() -> Result<Box<dyn AudioSource>, AudioError> {
    start("@DEFAULT_SOURCE@")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_little_endian_samples() {
        assert_eq!(samples(&[1, 0, 0, 128]), [1, i16::MIN]);
        assert_eq!(BLOCK, 1920);
    }
}
