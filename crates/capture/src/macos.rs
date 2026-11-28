//! ScreenCaptureKit(애플의 화면 캡처 프레임워크) 구현.

use std::sync::mpsc::{SyncSender, sync_channel};
use std::time::Duration;

use core_graphics::access::ScreenCaptureAccess;
use core_graphics::display::CGDisplay;
use kcapture_core::{CaptureTarget, Error, Frame, MonitorId, MonitorInfo, PixelFormat};
use objc2_foundation::NSProcessInfo;
use screencapturekit::cm::{CMSampleBufferSCExt, SCFrameStatus};
use screencapturekit::cv::CVPixelBufferLockFlags;
use screencapturekit::prelude::*;
use screencapturekit::screenshot_manager::{CGImageExt, SCScreenshotManager};

use crate::{CaptureError, FrameSource, ScreenCapturer, crop};

mod watch;

/// macOS 13에서 첫 프레임을 기다리는 최대 시간.
const FIRST_FRAME_TIMEOUT: Duration = Duration::from_secs(5);

pub(crate) struct MacCapturer;

impl ScreenCapturer for MacCapturer {
    fn monitors(&self) -> Result<Vec<MonitorInfo>, CaptureError> {
        let mut monitors = shareable_content()?
            .displays()
            .iter()
            .map(monitor_info)
            .collect::<Result<Vec<_>, _>>()?;
        monitors.sort_by_key(|m| !m.is_primary);
        Ok(monitors)
    }

    fn grab(&self, target: &CaptureTarget) -> Result<Frame, CaptureError> {
        match *target {
            CaptureTarget::Monitor { id } => grab_monitor(id),
            CaptureTarget::Region { monitor, rect } => crop(&grab_monitor(monitor)?, rect),
            CaptureTarget::Window { .. } => Err(Error::Unsupported("창 캡처").into()),
        }
    }

    fn watch(&self, target: &CaptureTarget) -> Result<Box<dyn FrameSource>, CaptureError> {
        self.watch_at(target, watch::DEFAULT_FPS)
    }

    fn watch_at(
        &self,
        target: &CaptureTarget,
        max_fps: u32,
    ) -> Result<Box<dyn FrameSource>, CaptureError> {
        let (id, region) = match *target {
            CaptureTarget::Monitor { id } => (id, None),
            CaptureTarget::Region { monitor, rect } => (monitor, Some(rect)),
            CaptureTarget::Window { .. } => return Err(Error::Unsupported("창 캡처").into()),
        };
        Ok(Box::new(watch::start(id, region, max_fps)?))
    }
}

/// 모니터 전체를 한 장 찍는다.
fn grab_monitor(id: MonitorId) -> Result<Frame, CaptureError> {
    let display = shareable_content()?
        .displays()
        .into_iter()
        .find(|d| d.display_id() == id.0)
        .ok_or(CaptureError::MonitorNotFound(id))?;
    let info = monitor_info(&display)?;
    let filter = SCContentFilter::create()
        .with_display(&display)
        .with_excluding_windows(&[])
        .build()
        .map_err(failed)?;
    let config = SCStreamConfiguration::new()
        .with_width(info.width)
        .with_height(info.height)
        .with_pixel_format(screencapturekit::prelude::PixelFormat::BGRA)
        // 색 정보 없이 저장해도 색이 달라지지 않도록 sRGB(표준 색 공간)로 받는다.
        .with_color_space_name("kCGColorSpaceSRGB")
        .map_err(failed)?
        .with_shows_cursor(false);
    // 단일 캡처는 macOS 14부터 제공된다.
    if NSProcessInfo::processInfo()
        .operatingSystemVersion()
        .majorVersion
        >= 14
    {
        single_shot(&filter, &config)
    } else {
        first_stream_frame(&filter, &config)
    }
}

fn failed(e: impl std::fmt::Display) -> CaptureError {
    CaptureError::Failed(e.to_string())
}

fn shareable_content() -> Result<SCShareableContent, CaptureError> {
    let access = ScreenCaptureAccess;
    if !access.preflight() {
        // 처음이면 OS가 허용 안내를 띄운다.
        access.request();
        return Err(CaptureError::PermissionDenied);
    }
    SCShareableContent::get().map_err(failed)
}

fn monitor_info(display: &SCDisplay) -> Result<MonitorInfo, CaptureError> {
    let id = display.display_id();
    let cg = CGDisplay::new(id);
    let mode = cg
        .display_mode()
        .filter(|m| m.width() > 0)
        .ok_or_else(|| CaptureError::Failed("화면 모드를 읽을 수 없습니다".to_owned()))?;
    let scale = mode.pixel_width() as f64 / mode.width() as f64;
    // SCDisplay의 크기는 점(배율 적용 전) 단위다.
    let pixels = |points: u32| (f64::from(points) * scale).round() as u32;
    Ok(MonitorInfo {
        id: MonitorId(id),
        width: pixels(display.width()),
        height: pixels(display.height()),
        scale,
        is_primary: id == CGDisplay::main().id,
        is_builtin: cg.is_builtin(),
        origin: (cg.bounds().origin.x, cg.bounds().origin.y),
    })
}

fn single_shot(
    filter: &SCContentFilter,
    config: &SCStreamConfiguration,
) -> Result<Frame, CaptureError> {
    let image = SCScreenshotManager::capture_image(filter, config).map_err(failed)?;
    let mut data = image.rgba_data().map_err(failed)?;
    // RGBA를 BGRA로 바꾼다.
    for pixel in data.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let size = |v: usize| u32::try_from(v).map_err(failed);
    Ok(Frame::new(
        size(image.width())?,
        size(image.height())?,
        PixelFormat::Bgra8,
        Duration::ZERO,
        data,
    )?)
}

struct FirstFrame(SyncSender<(usize, usize, Vec<u8>)>);

impl SCStreamOutputTrait for FirstFrame {
    fn did_output_sample_buffer(&self, sample: CMSampleBuffer, kind: SCStreamOutputType) {
        if !matches!(kind, SCStreamOutputType::Screen)
            || !matches!(sample.frame_status(), Some(SCFrameStatus::Complete))
        {
            return;
        }
        if let Some(frame) = copy_bgra(&sample) {
            // 첫 장만 쓰므로 이후 전송 실패는 무시한다.
            let _ = self.0.try_send(frame);
        }
    }
}

/// 줄 여백을 뺀 BGRA 데이터를 복사한다.
fn copy_bgra(sample: &CMSampleBuffer) -> Option<(usize, usize, Vec<u8>)> {
    let buffer = sample.pixel_buffer()?;
    let guard = buffer.lock(CVPixelBufferLockFlags::READ_ONLY).ok()?;
    let (width, height, stride) = (guard.width(), guard.height(), guard.bytes_per_row());
    let base = guard.base_address();
    if base.is_null() || stride < width * 4 || stride == 0 {
        return None;
    }
    // SAFETY: 잠금(guard)이 유지되는 동안 base부터 stride * height 바이트가 유효하다.
    let data = unsafe { std::slice::from_raw_parts(base, stride * height) };
    let mut bgra = Vec::with_capacity(width * height * 4);
    for row in data.chunks_exact(stride) {
        bgra.extend_from_slice(&row[..width * 4]);
    }
    Some((width, height, bgra))
}

fn first_stream_frame(
    filter: &SCContentFilter,
    config: &SCStreamConfiguration,
) -> Result<Frame, CaptureError> {
    let (tx, rx) = sync_channel(1);
    let mut stream = SCStream::new(filter, config).map_err(failed)?;
    stream
        .add_output_handler(FirstFrame(tx), SCStreamOutputType::Screen)
        .map_err(failed)?;
    stream.start_capture().map_err(failed)?;
    let received = rx.recv_timeout(FIRST_FRAME_TIMEOUT);
    let stopped = stream.stop_capture();
    let (width, height, data) = received.map_err(failed)?;
    stopped.map_err(failed)?;
    let size = |v: usize| u32::try_from(v).map_err(failed);
    Ok(Frame::new(
        size(width)?,
        size(height)?,
        PixelFormat::Bgra8,
        Duration::ZERO,
        data,
    )?)
}
