//! 화면이 바뀔 때마다 프레임을 받는 연속 수집.

use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use kcapture_core::{Frame, MonitorId, PixelFormat, Rect};
use screencapturekit::cm::{CMSampleBufferSCExt, CMTime, SCFrameStatus};
use screencapturekit::cv::CVPixelBufferLockFlags;
use screencapturekit::prelude::*;
use screencapturekit::stream::delegate_trait::SCStreamDelegateTrait;

use super::{failed, monitor_info, shareable_content};
use crate::{CaptureError, FrameSource};

/// 1초에 받는 기본 최대 프레임 수.
pub(super) const DEFAULT_FPS: u32 = 30;

#[derive(Default)]
struct Slot {
    frame: Option<Frame>,
    error: Option<String>,
}

/// 수집 스레드와 받는 쪽이 함께 쓰는 자리. 가장 최근 프레임 하나만 둔다.
#[derive(Default)]
struct Shared {
    slot: Mutex<Slot>,
    changed: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Slot> {
        self.slot.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

struct Output {
    shared: Arc<Shared>,
    region: Rect,
    started: Instant,
}

impl SCStreamOutputTrait for Output {
    fn did_output_sample_buffer(&self, sample: CMSampleBuffer, kind: SCStreamOutputType) {
        if !matches!(kind, SCStreamOutputType::Screen)
            || !matches!(sample.frame_status(), Some(SCFrameStatus::Complete))
        {
            return;
        }
        let Some(data) = copy_region(&sample, self.region) else {
            self.shared.lock().error = Some("화면 데이터를 읽지 못했습니다".to_owned());
            self.shared.changed.notify_all();
            return;
        };
        let frame = Frame::new(
            self.region.w,
            self.region.h,
            PixelFormat::Bgra8,
            self.started.elapsed(),
            data,
        );
        let mut slot = self.shared.lock();
        match frame {
            Ok(frame) => slot.frame = Some(frame),
            Err(e) => slot.error = Some(e.to_string()),
        }
        drop(slot);
        self.shared.changed.notify_all();
    }
}

struct Delegate(Arc<Shared>);

impl SCStreamDelegateTrait for Delegate {
    fn did_stop_with_error(&self, error: screencapturekit::error::SCError) {
        self.0.lock().error = Some(error.to_string());
        self.0.changed.notify_all();
    }
}

/// 전체 화면 프레임에서 `region` 부분의 BGRA 데이터만 복사한다.
fn copy_region(sample: &CMSampleBuffer, region: Rect) -> Option<Vec<u8>> {
    let buffer = sample.pixel_buffer()?;
    let guard = buffer.lock(CVPixelBufferLockFlags::READ_ONLY).ok()?;
    let (width, height, stride) = (guard.width(), guard.height(), guard.bytes_per_row());
    let base = guard.base_address();
    let (x, y) = (
        usize::try_from(region.x).ok()?,
        usize::try_from(region.y).ok()?,
    );
    let (w, h) = (region.w as usize, region.h as usize);
    if base.is_null() || stride < width * 4 || stride == 0 || x + w > width || y + h > height {
        return None;
    }
    // SAFETY: 잠금(guard)이 유지되는 동안 base부터 stride * height 바이트가 유효하다.
    let data = unsafe { std::slice::from_raw_parts(base, stride * height) };
    let mut out = Vec::with_capacity(w * h * 4);
    for row in data.chunks_exact(stride).skip(y).take(h) {
        out.extend_from_slice(&row[x * 4..(x + w) * 4]);
    }
    Some(out)
}

pub(super) struct Watch {
    stream: SCStream,
    shared: Arc<Shared>,
}

pub(super) fn start(
    id: MonitorId,
    region: Option<Rect>,
    max_fps: u32,
) -> Result<Watch, CaptureError> {
    let content = shareable_content()?;
    let display = content
        .displays()
        .into_iter()
        .find(|d| d.display_id() == id.0)
        .ok_or(CaptureError::MonitorNotFound(id))?;
    let info = monitor_info(&display)?;
    let region = region.unwrap_or(Rect {
        x: 0,
        y: 0,
        w: info.width,
        h: info.height,
    });
    let inside = |start: i32, len: u32, max: u32| {
        u32::try_from(start)
            .ok()
            .is_some_and(|s| len > 0 && s.checked_add(len).is_some_and(|end| end <= max))
    };
    if !inside(region.x, region.w, info.width) || !inside(region.y, region.h, info.height) {
        return Err(CaptureError::InvalidRegion);
    }

    // 이 프로그램의 창(진행 패널 등)은 나중에 만들어진 것까지 모두 뺀다.
    let own = i32::try_from(std::process::id()).map_err(failed)?;
    let applications = content.applications();
    let excluded: Vec<_> = applications
        .iter()
        .filter(|a| a.process_id() == own)
        .collect();
    let filter = SCContentFilter::create()
        .with_display(&display)
        .with_excluding_applications(&excluded, &[])
        .build()
        .map_err(failed)?;
    // 영역만 요청하면 배율 때문에 다시 그려질 수 있어, 전체를 원래 크기로 받아 잘라 낸다.
    let config = SCStreamConfiguration::new()
        .with_width(info.width)
        .with_height(info.height)
        .with_pixel_format(screencapturekit::prelude::PixelFormat::BGRA)
        .with_color_space_name("kCGColorSpaceSRGB")
        .map_err(failed)?
        .with_shows_cursor(false)
        .with_minimum_frame_interval(&CMTime::new(
            1,
            i32::try_from(max_fps.max(1)).map_err(failed)?,
        ));
    let shared = Arc::new(Shared::default());
    let mut stream = SCStream::new_with_delegate(&filter, &config, Delegate(Arc::clone(&shared)))
        .map_err(failed)?;
    stream
        .add_output_handler(
            Output {
                shared: Arc::clone(&shared),
                region,
                started: Instant::now(),
            },
            SCStreamOutputType::Screen,
        )
        .map_err(failed)?;
    stream.start_capture().map_err(failed)?;
    Ok(Watch { stream, shared })
}

impl FrameSource for Watch {
    fn next_frame(&mut self, timeout: Duration) -> Result<Option<Frame>, CaptureError> {
        let slot = self.shared.lock();
        let (mut slot, _) = self
            .shared
            .changed
            .wait_timeout_while(slot, timeout, |s| s.frame.is_none() && s.error.is_none())
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(error) = slot.error.take() {
            return Err(CaptureError::Failed(error));
        }
        Ok(slot.frame.take())
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        // 이미 멈춘 수집은 실패해도 된다.
        let _ = self.stream.stop_capture();
    }
}
