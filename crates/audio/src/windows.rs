//! WASAPI(윈도우의 소리 API)로 컴퓨터 소리(루프백: 나가는 소리를 되받기)와 마이크를 받는다.

use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{
    Device, FromSample, InputCallbackInfo, SampleFormat, SizedSample, Stream, StreamConfig,
};

use crate::resample::Resampler;
use crate::{AudioError, AudioSource, Chunk};

/// 가져가지 않은 조각을 이보다 많이 쌓지 않는다(약 1분).
const KEPT_CHUNKS: usize = 6000;

#[derive(Default)]
struct Slot {
    chunks: Vec<Chunk>,
    error: Option<String>,
    /// 처음 받은 조각의 녹음 시각. (장치 시각, 같은 순간의 단조 시계)
    base: Option<(cpal::StreamInstant, Instant)>,
    resampler: Resampler,
}

type Shared = Arc<Mutex<Slot>>;

fn lock(shared: &Shared) -> MutexGuard<'_, Slot> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

fn failed(e: impl std::fmt::Display) -> AudioError {
    AudioError::Failed(e.to_string())
}

/// 여러 채널이 번갈아 놓인 표본에서 (왼쪽, 오른쪽)을 읽는다. 채널이 하나면 양쪽에 같이 쓴다.
fn pairs(data: &[f32], channels: usize) -> Vec<[f32; 2]> {
    data.chunks_exact(channels.max(1))
        .map(|frame| [frame[0], *frame.get(1).unwrap_or(&frame[0])])
        .collect()
}

fn keep(shared: &Shared, rate: u32, input: &[[f32; 2]], info: &InputCallbackInfo) {
    let arrived = Instant::now();
    let stamp = info.timestamp();
    // 녹음된 순간부터 지금까지 지난 시간.
    let delay = stamp
        .callback
        .duration_since(&stamp.capture)
        .unwrap_or_default();
    let mut slot = lock(shared);
    let samples = slot.resampler.convert(rate, input);
    // 도착 시각은 들쭉날쭉하므로, 첫 조각으로 기준을 정한 뒤에는 장치 시각의 차이를 쓴다.
    let (first, base) = *slot
        .base
        .get_or_insert_with(|| (stamp.capture, arrived.checked_sub(delay).unwrap_or(arrived)));
    let since: Duration = stamp.capture.duration_since(&first).unwrap_or_default();
    if slot.chunks.len() < KEPT_CHUNKS {
        slot.chunks.push(Chunk {
            start: base + since,
            samples,
        });
    }
}

fn input<T>(device: &Device, config: &StreamConfig, shared: &Shared) -> Result<Stream, AudioError>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let (rate, channels) = (config.sample_rate.0, usize::from(config.channels));
    let (data, errors) = (Arc::clone(shared), Arc::clone(shared));
    device
        .build_input_stream(
            config,
            move |samples: &[T], info: &InputCallbackInfo| {
                let values: Vec<f32> = samples
                    .iter()
                    .map(|&s| <f32 as FromSample<T>>::from_sample_(s))
                    .collect();
                keep(&data, rate, &pairs(&values, channels), info);
            },
            move |e| lock(&errors).error = Some(e.to_string()),
            None,
        )
        .map_err(failed)
}

/// 아무 소리도 내지 않는 출력. 재생하는 것이 없으면 루프백은 아무것도 주지 않아, 조용한 부분과
/// 녹음이 끊긴 것을 구별할 수 없다.
fn silence(device: &Device, config: &cpal::SupportedStreamConfig) -> Result<Stream, AudioError> {
    let stream = device
        .build_output_stream_raw(
            &config.config(),
            config.sample_format(),
            |data, _| data.bytes_mut().fill(0),
            // 조용한 출력이 실패해도 녹음 쪽이 따로 알린다.
            |e| eprintln!("무음 출력 오류: {e}"),
            None,
        )
        .map_err(failed)?;
    stream.play().map_err(failed)?;
    Ok(stream)
}

fn open(system: bool, shared: &Shared) -> Result<Vec<Stream>, AudioError> {
    let host = cpal::default_host();
    let (device, config) = if system {
        let device = host
            .default_output_device()
            .ok_or_else(|| failed("소리를 내는 장치(스피커)가 없습니다"))?;
        let config = device.default_output_config().map_err(failed)?;
        (device, config)
    } else {
        let device = host
            .default_input_device()
            .ok_or_else(|| failed("마이크가 없습니다"))?;
        let config = device.default_input_config().map_err(failed)?;
        (device, config)
    };
    let mut streams = Vec::new();
    if system {
        streams.push(silence(&device, &config)?);
    }
    // 출력 장치에서 입력 흐름을 열면 윈도우의 루프백이 된다.
    let shape = config.config();
    let stream = match config.sample_format() {
        SampleFormat::F32 => input::<f32>(&device, &shape, shared)?,
        SampleFormat::I16 => input::<i16>(&device, &shape, shared)?,
        SampleFormat::I32 => input::<i32>(&device, &shape, shared)?,
        SampleFormat::U16 => input::<u16>(&device, &shape, shared)?,
        other => return Err(failed(format!("다루지 않는 소리 형식입니다: {other}"))),
    };
    stream.play().map_err(failed)?;
    streams.push(stream);
    Ok(streams)
}

/// 흐름은 만든 스레드에서만 다룰 수 있어, 전용 스레드가 버릴 때까지 붙들고 있다.
struct Recording {
    shared: Shared,
    stop: Option<Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for Recording {
    fn drop(&mut self) {
        // 보내는 쪽을 버리면 스레드가 깨어난다.
        self.stop.take();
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

fn start(system: bool) -> Result<Box<dyn AudioSource>, AudioError> {
    let shared = Shared::default();
    let (stop, stopped) = channel::<()>();
    let (ready, opened) = channel();
    let own = Arc::clone(&shared);
    let thread = thread::Builder::new()
        .name("sound".to_owned())
        .spawn(move || match open(system, &own) {
            Ok(streams) => {
                // 기다리는 쪽이 없으면 바로 끝낸다.
                if ready.send(Ok(())).is_ok() {
                    let _ = stopped.recv();
                }
                drop(streams);
            }
            Err(e) => {
                let _ = ready.send(Err(e));
            }
        })
        .map_err(failed)?;
    opened
        .recv()
        .map_err(|_| failed("녹음을 시작하지 못했습니다"))??;
    Ok(Box::new(Recording {
        shared,
        stop: Some(stop),
        thread: Some(thread),
    }))
}

pub(crate) fn start_system() -> Result<Box<dyn AudioSource>, AudioError> {
    start(true)
}

pub(crate) fn start_microphone() -> Result<Box<dyn AudioSource>, AudioError> {
    start(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_the_first_two_channels_and_doubles_mono() {
        assert_eq!(
            pairs(&[0.1, 0.2, 0.3, 0.4, 0.5, 0.6], 3),
            [[0.1, 0.2], [0.4, 0.5]]
        );
        assert_eq!(pairs(&[0.5, -0.5], 1), [[0.5, 0.5], [-0.5, -0.5]]);
    }
}
