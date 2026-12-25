//! ScreenCaptureKit(애플의 화면 캡처 프레임워크) 구현.

use std::sync::mpsc::{SyncSender, sync_channel};
use std::time::Duration;

use core_graphics::access::ScreenCaptureAccess;
use core_graphics::display::CGDisplay;
use core_graphics::image::CGImageRef;
use foreign_types::ForeignTypeRef;
use kcapture_core::{CaptureTarget, Error, Frame, MonitorId, MonitorInfo, PixelFormat};
use objc2_foundation::NSProcessInfo;
use screencapturekit::cm::{CMSampleBufferSCExt, SCFrameStatus};
use screencapturekit::cv::CVPixelBufferLockFlags;
use screencapturekit::prelude::*;
use screencapturekit::screenshot_manager::{CGImage, CGImageExt, SCScreenshotManager};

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
    let data = match stored_bgra(&image) {
        Some(data) => data,
        None => redrawn_bgra(&image)?,
    };
    let size = |v: usize| u32::try_from(v).map_err(failed);
    Ok(Frame::new(
        size(image.width())?,
        size(image.height())?,
        PixelFormat::Bgra8,
        Duration::ZERO,
        data,
    )?)
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGImageGetBitmapInfo(image: *const std::ffi::c_void) -> u32;
}

/// 이미지에 담긴 데이터를 그대로 복사한다. BGRA 8비트가 아니면 `None`이다.
///
/// 이미지를 다시 그리면(`rgba_data`) macOS가 만든 화면 한 장 크기의 버퍼가 반환되지 않고 남는다.
fn stored_bgra(image: &CGImage) -> Option<Vec<u8>> {
    // SAFETY: `image`가 살아 있는 동안 그 CGImageRef를 빌려 쓴다. 소유권은 넘기지 않는다.
    let raw = unsafe { CGImageRef::from_ptr(image.as_ptr().cast()) };
    // SAFETY: 살아 있는 CGImageRef의 값을 읽기만 한다.
    if raw.bits_per_component() != 8
        || raw.bits_per_pixel() != 32
        || !is_bgra(unsafe { CGImageGetBitmapInfo(image.as_ptr().cast()) })
    {
        return None;
    }
    pack_rows(
        raw.data().bytes(),
        raw.width(),
        raw.height(),
        raw.bytes_per_row(),
    )
}

/// 픽셀의 바이트 순서가 B, G, R, A인지 여부.
fn is_bgra(bitmap_info: u32) -> bool {
    // 32비트 리틀 엔디언이면서 알파(또는 빈 값)가 앞에 있는 형식이다.
    const BYTE_ORDER_MASK: u32 = 0x7000;
    const ORDER_32_LITTLE: u32 = 0x2000;
    const ALPHA_MASK: u32 = 0x1f;
    // premultipliedFirst, first, noneSkipFirst
    bitmap_info & BYTE_ORDER_MASK == ORDER_32_LITTLE
        && matches!(bitmap_info & ALPHA_MASK, 2 | 4 | 6)
}

/// 줄 여백을 뺀 픽셀 데이터. 크기가 맞지 않으면 `None`이다.
fn pack_rows(data: &[u8], width: usize, height: usize, stride: usize) -> Option<Vec<u8>> {
    let row = width.checked_mul(4)?;
    if row == 0 || height == 0 || stride < row {
        return None;
    }
    // 마지막 줄에는 여백이 없을 수 있다.
    if data.len() < stride.checked_mul(height - 1)?.checked_add(row)? {
        return None;
    }
    let mut packed = Vec::with_capacity(row.checked_mul(height)?);
    for line in data.chunks(stride).take(height) {
        packed.extend_from_slice(&line[..row]);
    }
    Some(packed)
}

/// 데이터를 그대로 쓸 수 없는 형식일 때만 다시 그려서 BGRA로 만든다.
fn redrawn_bgra(image: &CGImage) -> Result<Vec<u8>, CaptureError> {
    let mut data = image.rgba_data().map_err(failed)?;
    // RGBA를 BGRA로 바꾼다.
    for pixel in data.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Ok(data)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn row_padding_is_removed() {
        // 2×2 픽셀, 줄마다 여백 4바이트. 마지막 줄의 여백은 없다.
        let data: Vec<u8> = (0..20).collect();
        let packed = pack_rows(&data, 2, 2, 12);
        assert_eq!(
            packed,
            Some(vec![0, 1, 2, 3, 4, 5, 6, 7, 12, 13, 14, 15, 16, 17, 18, 19])
        );
        assert_eq!(pack_rows(&data[..19], 2, 2, 12), None);
        assert_eq!(pack_rows(&data, 2, 2, 4), None);
    }

    #[test]
    fn only_bgra_layout_is_copied_as_is() {
        assert!(is_bgra(0x2002));
        assert!(is_bgra(0x2006));
        // RGBA(기본 순서, 알파가 뒤)와 리틀 엔디언 ABGR은 다시 그려야 한다.
        assert!(!is_bgra(0x0001));
        assert!(!is_bgra(0x2001));
    }
}
