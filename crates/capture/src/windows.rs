//! Windows 구현. 스크린샷은 xcap(화면 캡처 라이브러리)으로 찍는다.
//!
//! 연속 화면 수집(스크롤 캡처, 영상 녹화)은 아직 지원하지 않는다.

use std::time::Duration;

use ::windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use kcapture_core::{CaptureTarget, Error, Frame, MonitorId, MonitorInfo, PixelFormat};
use xcap::{Monitor, XCapError};

use crate::{CaptureError, FrameSource, ScreenCapturer, crop};

pub(crate) struct WindowsCapturer;

impl WindowsCapturer {
    pub(crate) fn new() -> Self {
        // 화면 배율이 1배가 아니어도 실제 픽셀과 좌표를 받는다.
        // SAFETY: 상수 하나를 넘겨 이 프로세스의 배율 인식 방식을 정한다.
        // 창 도구가 먼저 정했으면 실패하며, 그때는 이미 정해진 방식을 쓴다.
        let _ =
            unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
        Self
    }
}

impl ScreenCapturer for WindowsCapturer {
    fn monitors(&self) -> Result<Vec<MonitorInfo>, CaptureError> {
        let mut monitors = Monitor::all()
            .map_err(failed)?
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

    fn watch(&self, _target: &CaptureTarget) -> Result<Box<dyn FrameSource>, CaptureError> {
        Err(Error::Unsupported("윈도우의 연속 화면 수집").into())
    }
}

fn failed(e: XCapError) -> CaptureError {
    CaptureError::Failed(e.to_string())
}

fn monitor_info(monitor: &Monitor) -> Result<MonitorInfo, CaptureError> {
    let scale = f64::from(monitor.scale_factor().map_err(failed)?);
    let position = (monitor.x().map_err(failed)?, monitor.y().map_err(failed)?);
    Ok(MonitorInfo {
        id: MonitorId(monitor.id().map_err(failed)?),
        width: monitor.width().map_err(failed)?,
        height: monitor.height().map_err(failed)?,
        scale,
        is_primary: monitor.is_primary().map_err(failed)?,
        // 알 수 없으면 외부 모니터로 표시한다.
        is_builtin: monitor.is_builtin().unwrap_or(false),
        // 윈도우의 위치는 실제 픽셀이므로, 배율을 곱하면 되돌아오게 나눠 둔다.
        origin: (f64::from(position.0) / scale, f64::from(position.1) / scale),
    })
}

fn grab_monitor(id: MonitorId) -> Result<Frame, CaptureError> {
    let monitor = Monitor::all()
        .map_err(failed)?
        .into_iter()
        .find(|m| m.id().is_ok_and(|found| found == id.0))
        .ok_or(CaptureError::MonitorNotFound(id))?;
    let image = monitor.capture_image().map_err(failed)?;
    let (width, height) = image.dimensions();
    let mut data = image.into_raw();
    // RGBA를 BGRA로 바꾸고 불투명하게 한다.
    for pixel in data.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
        pixel[3] = 255;
    }
    Ok(Frame::new(
        width,
        height,
        PixelFormat::Bgra8,
        Duration::ZERO,
        data,
    )?)
}
