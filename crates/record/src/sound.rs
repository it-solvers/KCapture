//! 소리를 영상과 같은 시간에 맞춰 임시 파일에 쓴다.

use std::fs::{File, OpenOptions};
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use kcapture_audio::{AudioSource, CHANNELS, Chunk, RATE};

use crate::pacer::Pacer;

/// 한 시점의 표본 묶음(왼쪽·오른쪽)의 바이트 수.
const FRAME_BYTES: u64 = CHANNELS as u64 * 2;
/// 녹음 시각과 파일의 위치가 이 표본 수(40ms) 안에서 다르면 이어 붙인다.
const TOLERANCE: u64 = RATE as u64 / 25;

/// 함께 녹음할 소리. 없는 것은 녹음하지 않는다.
#[derive(Default)]
pub struct Sounds {
    /// 컴퓨터에서 나는 소리.
    pub system: Option<Box<dyn AudioSource>>,
    /// 마이크.
    pub microphone: Option<Box<dyn AudioSource>>,
}

/// 녹화 중에 컴퓨터 소리와 마이크를 쓰는 임시 파일. 영상 임시 파일 옆에 둔다.
///
/// 머리말 없는 16비트 스테레오 표본이라 도중에 끊겨도 그때까지 읽을 수 있다.
pub(crate) fn audio_paths(temp: &Path) -> [PathBuf; 2] {
    [temp.with_extension("pcm"), temp.with_extension("mic.pcm")]
}

/// 소리마다 임시 파일을 만든다. 쓰지 않는 소리의 지난 파일은 이번 영상에 섞이지 않게 지운다.
pub(crate) fn tracks(sounds: Sounds, temp: &Path) -> io::Result<Vec<Track>> {
    let [system, microphone] = audio_paths(temp);
    let mut made = Vec::new();
    for (source, path, name) in [
        (sounds.system, system, "컴퓨터 소리"),
        (sounds.microphone, microphone, "마이크"),
    ] {
        match source {
            Some(source) => made.push(Track::create(source, &path, name)?),
            None => match std::fs::remove_file(&path) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
                _ => {}
            },
        }
    }
    Ok(made)
}

fn frames(length: Duration) -> u64 {
    u64::try_from(length.as_nanos() * u128::from(RATE) / 1_000_000_000).unwrap_or(u64::MAX)
}

/// 녹음 중인 소리 하나.
pub(crate) struct Track {
    /// 사용자에게 알릴 때의 이름.
    name: &'static str,
    source: Option<Box<dyn AudioSource>>,
    file: BufWriter<File>,
    /// 파일에 쓴 표본 묶음 수.
    written: u64,
    /// 녹음이 끊겼으면 그 이유.
    lost: Option<String>,
}

impl Track {
    pub(crate) fn create(
        source: Box<dyn AudioSource>,
        path: &Path,
        name: &'static str,
    ) -> io::Result<Self> {
        let file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(path)?;
        Ok(Self {
            name,
            source: Some(source),
            file: BufWriter::new(file),
            written: 0,
            lost: None,
        })
    }

    /// 지금까지 녹음된 조각을 파일에 쓴다. 일시정지 중에 녹음된 것은 버린다.
    ///
    /// 녹음이 끊기면 이유를 기억하고 더 받지 않는다. 파일에 쓰지 못할 때만 오류다.
    pub(crate) fn collect(&mut self, pacer: &Pacer) -> io::Result<()> {
        let Some(source) = &mut self.source else {
            return Ok(());
        };
        match source.drain() {
            Ok(chunks) => chunks.iter().try_for_each(|chunk| self.place(chunk, pacer)),
            Err(e) => {
                self.lost = Some(format!("{}: {e}", self.name));
                self.source = None;
                Ok(())
            }
        }
    }

    fn place(&mut self, chunk: &Chunk, pacer: &Pacer) -> io::Result<()> {
        let Some((since, before)) = pacer.segment() else {
            return Ok(());
        };
        let channels = usize::from(CHANNELS);
        // 이번 녹화 구간을 시작하기 전의 부분은 뺀다.
        let early = frames(since.saturating_duration_since(chunk.start));
        let mut skip = usize::try_from(early).unwrap_or(usize::MAX);
        let length = chunk.samples.len() / channels;
        if skip >= length {
            return Ok(());
        }
        let at = frames(before + chunk.start.saturating_duration_since(since));
        if at > self.written + TOLERANCE {
            self.silence(at - self.written)?;
        } else if at + TOLERANCE < self.written {
            // 이미 채운 시간과 겹치는 부분은 버린다.
            let overlap = usize::try_from(self.written - at).unwrap_or(usize::MAX);
            skip = skip.saturating_add(overlap).min(length);
        }
        for sample in &chunk.samples[skip * channels..length * channels] {
            self.file.write_all(&sample.to_le_bytes())?;
        }
        self.written += (length - skip) as u64;
        Ok(())
    }

    fn silence(&mut self, count: u64) -> io::Result<()> {
        io::copy(
            &mut io::Read::take(io::repeat(0), count * FRAME_BYTES),
            &mut self.file,
        )?;
        self.written += count;
        Ok(())
    }

    /// 영상 길이에 맞춰 모자란 끝은 무음으로 채우고 넘친 끝은 자른다. 끊긴 이유를 돌려준다.
    pub(crate) fn finish(mut self, length: Duration) -> io::Result<Option<String>> {
        let target = frames(length);
        if target > self.written {
            self.silence(target - self.written)?;
        }
        let file = self
            .file
            .into_inner()
            .map_err(io::IntoInnerError::into_error)?;
        file.set_len(target * FRAME_BYTES)?;
        Ok(self.lost)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use kcapture_audio::AudioError;

    use super::*;

    /// 한 번에 하나씩 조각을 주고, 다 주면 끊긴다.
    struct Script(Vec<Chunk>);

    impl AudioSource for Script {
        fn drain(&mut self) -> Result<Vec<Chunk>, AudioError> {
            if self.0.is_empty() {
                return Err(AudioError::Failed("시험용 끊김".to_owned()));
            }
            Ok(vec![self.0.remove(0)])
        }
    }

    #[test]
    fn places_sound_on_the_recording_time() {
        let path = std::env::temp_dir().join(format!("kcapture-소리-{}.pcm", std::process::id()));
        let start = Instant::now();
        let at = |millis| start + Duration::from_millis(millis);
        // 0.1초짜리 조각. 값으로 구분한다.
        let chunk = |millis, value| Chunk {
            start: at(millis),
            samples: vec![value; 4800 * 2],
        };
        // 녹화 전 절반, 0.5초의 빈 구간 뒤, 일시정지 중, 다시 시작한 뒤.
        let source = Script(vec![
            Chunk {
                start: start - Duration::from_millis(50),
                samples: vec![1; 4800 * 2],
            },
            chunk(500, 2),
            chunk(1500, 3),
            chunk(3000, 4),
        ]);
        let Ok(mut track) = Track::create(Box::new(source), &path, "시험") else {
            panic!("임시 파일을 만들지 못했습니다");
        };
        let mut pacer = Pacer::new(10, start);
        assert!(track.collect(&pacer).is_ok());
        assert!(track.collect(&pacer).is_ok());
        pacer.pause(at(1000));
        assert!(track.collect(&pacer).is_ok());
        pacer.resume(at(3000));
        assert!(track.collect(&pacer).is_ok());
        assert!(track.collect(&pacer).is_ok());
        let lost = track.finish(Duration::from_millis(1200));
        assert!(lost.is_ok_and(|reason| reason.is_some_and(|r| r.contains("끊김"))));

        let data = std::fs::read(&path).unwrap_or_default();
        assert_eq!(data.len(), 57_600 * 4);
        let value = |millis: usize| data[millis * 48 * 4];
        assert_eq!(
            [
                value(10),
                value(200),
                value(550),
                value(700),
                value(1050),
                value(1150)
            ],
            [1, 0, 2, 0, 4, 0]
        );
        let _ = std::fs::remove_file(&path);
    }
}
