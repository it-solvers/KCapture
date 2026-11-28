//! ScreenCaptureKit으로 컴퓨터 소리를 받는다. 화면 녹화 권한을 함께 쓴다.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use screencapturekit::cm::CMTime;
use screencapturekit::prelude::*;
use screencapturekit::stream::delegate_trait::SCStreamDelegateTrait;

use crate::{AudioError, AudioSource, CHANNELS, Chunk, RATE};

/// 가져가지 않은 조각을 이보다 많이 쌓지 않는다(약 1분).
const KEPT_CHUNKS: usize = 3000;

#[derive(Default)]
struct Slot {
    chunks: Vec<Chunk>,
    error: Option<String>,
    /// 처음 받은 조각의 녹음 시각. (장치 시계의 초, 같은 순간의 단조 시계)
    base: Option<(f64, Instant)>,
}

type Shared = Arc<Mutex<Slot>>;

fn lock(shared: &Shared) -> MutexGuard<'_, Slot> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// 채널별로 나뉜 32비트 실수 표본을 번갈아 놓인 16비트 표본으로 바꾼다.
/// 오른쪽이 없으면 왼쪽을 함께 쓴다.
fn interleave(left: &[u8], right: Option<&[u8]>) -> Vec<i16> {
    let convert = |bytes: &[u8; 4]| {
        let value = f32::from_le_bytes(*bytes).clamp(-1.0, 1.0);
        (value * f32::from(i16::MAX)).round() as i16
    };
    let (left, _) = left.as_chunks::<4>();
    let right = right.map_or(left, |bytes| bytes.as_chunks::<4>().0);
    left.iter()
        .zip(right)
        .flat_map(|(l, r)| [convert(l), convert(r)])
        .collect()
}

fn read(sample: &CMSampleBuffer) -> Option<Vec<i16>> {
    let format = sample.format_description()?;
    if !format.audio_is_float()
        || format.audio_bits_per_channel() != Some(32)
        || format.audio_sample_rate().map(|r| r.round() as u32) != Some(RATE)
    {
        return None;
    }
    let list = sample.audio_buffer_list().ok()?;
    let first = list.get(0)?;
    // 채널마다 버퍼가 따로 오는 형식만 다룬다.
    if first.number_channels != 1 {
        return None;
    }
    let second = list.get(1);
    Some(interleave(first.data(), second.map(|b| b.data())))
}

struct Output(Shared);

impl SCStreamOutputTrait for Output {
    fn did_output_sample_buffer(&self, sample: CMSampleBuffer, kind: SCStreamOutputType) {
        if !matches!(kind, SCStreamOutputType::Audio) {
            return;
        }
        let arrived = Instant::now();
        let samples = read(&sample);
        let pts = sample.presentation_timestamp().as_seconds();
        let mut slot = lock(&self.0);
        let (Some(samples), Some(pts)) = (samples, pts) else {
            slot.error = Some("알 수 없는 소리 형식입니다".to_owned());
            return;
        };
        let frames = samples.len() / usize::from(CHANNELS);
        let length = Duration::from_secs_f64(frames as f64 / f64::from(RATE));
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

struct SystemAudio {
    stream: SCStream,
    shared: Shared,
}

impl Drop for SystemAudio {
    fn drop(&mut self) {
        // 이미 끝난 수집이면 실패해도 된다.
        let _ = self.stream.stop_capture();
    }
}

impl AudioSource for SystemAudio {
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

pub(crate) fn start() -> Result<Box<dyn AudioSource>, AudioError> {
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
    // 화면은 쓰지 않으므로 가장 작게, 드물게 받는다.
    let config = SCStreamConfiguration::new()
        .with_width(2)
        .with_height(2)
        .with_minimum_frame_interval(&CMTime::new(1, 1))
        .with_captures_audio(true)
        .with_excludes_current_process_audio(true)
        .with_sample_rate(RATE as i32)
        .with_channel_count(i32::from(CHANNELS));
    let shared = Shared::default();
    let mut stream = SCStream::new_with_delegate(&filter, &config, Delegate(Arc::clone(&shared)))
        .map_err(failed)?;
    stream
        .add_output_handler(Output(Arc::clone(&shared)), SCStreamOutputType::Audio)
        .map_err(failed)?;
    stream.start_capture().map_err(failed)?;
    Ok(Box::new(SystemAudio { stream, shared }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn separate_channels_become_alternating_samples() {
        let bytes = |values: &[f32]| {
            values
                .iter()
                .flat_map(|v| v.to_le_bytes())
                .collect::<Vec<_>>()
        };
        let left = bytes(&[1.0, 0.0]);
        let right = bytes(&[-1.0, 2.0]);
        assert_eq!(interleave(&left, Some(&right)), [32767, -32767, 0, 32767]);
        assert_eq!(interleave(&left, None), [32767, 32767, 0, 0]);
    }
}
