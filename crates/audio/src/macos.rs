//! ScreenCaptureKit으로 컴퓨터 소리(화면 녹화 권한)와 마이크(마이크 권한, macOS 15 이상)를 받는다.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use screencapturekit::cm::CMTime;
use screencapturekit::prelude::*;
use screencapturekit::stream::delegate_trait::SCStreamDelegateTrait;

use crate::resample::Resampler;
use crate::{AudioError, AudioSource, CHANNELS, Chunk, RATE};

/// 가져가지 않은 조각을 이보다 많이 쌓지 않는다(약 1분).
const KEPT_CHUNKS: usize = 3000;

#[derive(Default)]
struct Slot {
    chunks: Vec<Chunk>,
    error: Option<String>,
    /// 처음 받은 조각의 녹음 시각. (장치 시계의 초, 같은 순간의 단조 시계)
    base: Option<(f64, Instant)>,
    resampler: Resampler,
}

type Shared = Arc<Mutex<Slot>>;

fn lock(shared: &Shared) -> MutexGuard<'_, Slot> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// 받은 표본을 (왼쪽, 오른쪽)으로 읽는다. 채널이 하나면 양쪽에 같이 쓴다.
///
/// `first`는 첫 버퍼와 그 안의 채널 수, `second`는 채널마다 버퍼가 따로 올 때의 둘째 버퍼다.
fn pairs(float: bool, first: (&[u8], usize), second: Option<&[u8]>) -> Option<Vec<[f32; 2]>> {
    let width = if float { 4 } else { 2 };
    let value = |bytes: &[u8]| -> f32 {
        match *bytes {
            [a, b, c, d] => f32::from_le_bytes([a, b, c, d]),
            [a, b] => f32::from(i16::from_le_bytes([a, b])) / f32::from(i16::MAX),
            _ => 0.0,
        }
    };
    let (data, channels) = first;
    if channels == 0 {
        return None;
    }
    let left = data.chunks_exact(width * channels);
    Some(match second {
        Some(other) if channels == 1 => left
            .zip(other.chunks_exact(width))
            .map(|(l, r)| [value(l), value(r)])
            .collect(),
        _ => left
            .map(|frame| {
                let l = value(&frame[..width]);
                let r = frame.get(width..width * 2).map_or(l, value);
                [l, r]
            })
            .collect(),
    })
}

/// 조각의 (표본 속도, 왼쪽·오른쪽 표본).
fn read(sample: &CMSampleBuffer) -> Option<(u32, Vec<[f32; 2]>)> {
    let format = sample.format_description()?;
    let float = format.audio_is_float();
    if format.audio_bits_per_channel() != Some(if float { 32 } else { 16 }) {
        return None;
    }
    let rate = format.audio_sample_rate()?.round() as u32;
    if rate == 0 {
        return None;
    }
    let list = sample.audio_buffer_list().ok()?;
    let first = list.get(0)?;
    let channels = usize::try_from(first.number_channels).ok()?;
    let second = list.get(1);
    let samples = pairs(float, (first.data(), channels), second.map(|b| b.data()))?;
    Some((rate, samples))
}

struct Output {
    shared: Shared,
    kind: SCStreamOutputType,
}

impl SCStreamOutputTrait for Output {
    fn did_output_sample_buffer(&self, sample: CMSampleBuffer, kind: SCStreamOutputType) {
        if kind != self.kind {
            return;
        }
        let arrived = Instant::now();
        let read = read(&sample);
        let pts = sample.presentation_timestamp().as_seconds();
        let mut slot = lock(&self.shared);
        let (Some((rate, input)), Some(pts)) = (read, pts) else {
            slot.error = Some("알 수 없는 소리 형식입니다".to_owned());
            return;
        };
        let length = Duration::from_secs_f64(input.len() as f64 / f64::from(rate));
        let samples = slot.resampler.convert(rate, &input);
        // 도착 시각은 들쭉날쭉하므로, 첫 조각으로 기준을 정한 뒤에는 장치 시각의 차이를 쓴다.
        let (base_pts, base) = *slot
            .base
            .get_or_insert_with(|| (pts, arrived.checked_sub(length).unwrap_or(arrived)));
        let start = base + Duration::from_secs_f64((pts - base_pts).max(0.0));
        if slot.chunks.len() < KEPT_CHUNKS {
            slot.chunks.push(Chunk { start, samples });
        }
    }
}

struct Delegate(Shared);

impl SCStreamDelegateTrait for Delegate {
    fn did_stop_with_error(&self, error: screencapturekit::error::SCError) {
        lock(&self.0).error = Some(error.to_string());
    }
}

struct Stream {
    stream: SCStream,
    shared: Shared,
}

impl Drop for Stream {
    fn drop(&mut self) {
        // 이미 끝난 수집이면 실패해도 된다.
        let _ = self.stream.stop_capture();
    }
}

impl AudioSource for Stream {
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

fn failed(e: impl std::fmt::Display) -> AudioError {
    AudioError::Failed(e.to_string())
}

/// 화면은 쓰지 않으므로 가장 작게, 드물게 받는 설정.
fn quiet_screen() -> SCStreamConfiguration {
    SCStreamConfiguration::new()
        .with_width(2)
        .with_height(2)
        .with_minimum_frame_interval(&CMTime::new(1, 1))
}

fn open(
    config: &SCStreamConfiguration,
    kind: SCStreamOutputType,
) -> Result<Box<dyn AudioSource>, AudioError> {
    let content = SCShareableContent::get().map_err(failed)?;
    let display = content
        .displays()
        .into_iter()
        .next()
        .ok_or_else(|| failed("모니터가 없습니다"))?;
    let filter = SCContentFilter::create()
        .with_display(&display)
        .with_excluding_windows(&[])
        .build()
        .map_err(failed)?;
    let shared = Shared::default();
    let mut stream = SCStream::new_with_delegate(&filter, config, Delegate(Arc::clone(&shared)))
        .map_err(failed)?;
    let output = Output {
        shared: Arc::clone(&shared),
        kind,
    };
    stream.add_output_handler(output, kind).map_err(failed)?;
    stream.start_capture().map_err(failed)?;
    Ok(Box::new(Stream { stream, shared }))
}

pub(crate) fn start() -> Result<Box<dyn AudioSource>, AudioError> {
    let config = quiet_screen()
        .with_captures_audio(true)
        .with_excludes_current_process_audio(true)
        .with_sample_rate(RATE as i32)
        .with_channel_count(i32::from(CHANNELS));
    open(&config, SCStreamOutputType::Audio)
}

pub(crate) fn start_microphone() -> Result<Box<dyn AudioSource>, AudioError> {
    let config = quiet_screen()
        .with_captures_microphone(true)
        .map_err(failed)?;
    open(&config, SCStreamOutputType::Microphone)
}

pub(crate) fn microphone_supported() -> bool {
    SCStreamConfiguration::new()
        .with_captures_microphone(true)
        .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_separate_alternating_and_single_channels() {
        let floats = |values: &[f32]| {
            values
                .iter()
                .flat_map(|v| v.to_le_bytes())
                .collect::<Vec<_>>()
        };
        let (left, right) = (floats(&[0.5, 0.25]), floats(&[-0.5, -0.25]));
        let expected = Some(vec![[0.5, -0.5], [0.25, -0.25]]);
        assert_eq!(pairs(true, (&left, 1), Some(&right)), expected);
        let both = floats(&[0.5, -0.5, 0.25, -0.25]);
        assert_eq!(pairs(true, (&both, 2), None), expected);
        // 16비트 한 채널은 양쪽에 같이 쓴다.
        let mono = i16::MAX.to_le_bytes();
        assert_eq!(pairs(false, (&mono, 1), None), Some(vec![[1.0, 1.0]]));
        assert_eq!(pairs(false, (&mono, 0), None), None);
    }
}
