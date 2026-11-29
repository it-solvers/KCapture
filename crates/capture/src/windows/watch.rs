//! Windows Graphics Capture(윈도우의 화면 캡처 API)로 화면이 바뀔 때마다 프레임을 받는다.

use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use kcapture_core::{Frame, MonitorId, PixelFormat, Rect};
use windows_capture::capture::{CaptureControl, Context, GraphicsCaptureApiHandler};
use windows_capture::frame::Frame as Screen;
use windows_capture::graphics_capture_api::{GraphicsCaptureApi, InternalCaptureControl};
use windows_capture::monitor::Monitor;
use windows_capture::settings::{
    ColorFormat, CursorCaptureSettings, DirtyRegionSettings, DrawBorderSettings,
    MinimumUpdateIntervalSettings, SecondaryWindowSettings, Settings,
};

use super::failed;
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

    fn put(&self, result: Result<Frame, String>) {
        let mut slot = self.lock();
        match result {
            Ok(frame) => slot.frame = Some(frame),
            Err(error) => slot.error = Some(error),
        }
        drop(slot);
        self.changed.notify_all();
    }
}

type Failure = Box<dyn std::error::Error + Send + Sync>;

struct Handler {
    shared: Arc<Shared>,
    region: Rect,
    started: Instant,
}

impl Handler {
    /// 모니터 전체 프레임에서 영역 부분만 복사한다.
    fn copy(&self, screen: &mut Screen<'_>) -> Result<Frame, Failure> {
        let Rect { x, y, w, h } = self.region;
        let (x, y) = (u32::try_from(x)?, u32::try_from(y)?);
        if x + w > screen.width() || y + h > screen.height() {
            return Err("화면 크기가 바뀌었습니다".into());
        }
        let buffer = screen.buffer_crop(x, y, x + w, y + h)?;
        let mut packed = Vec::new();
        let mut data = buffer.as_nopadding_buffer(&mut packed).to_vec();
        for pixel in data.as_chunks_mut::<4>().0 {
            pixel[3] = 255;
        }
        Ok(Frame::new(
            w,
            h,
            PixelFormat::Bgra8,
            self.started.elapsed(),
            data,
        )?)
    }
}

impl GraphicsCaptureApiHandler for Handler {
    type Flags = (Arc<Shared>, Rect);
    type Error = Failure;

    fn new(context: Context<Self::Flags>) -> Result<Self, Self::Error> {
        let (shared, region) = context.flags;
        Ok(Self {
            shared,
            region,
            started: Instant::now(),
        })
    }

    fn on_frame_arrived(
        &mut self,
        frame: &mut Screen<'_>,
        _control: InternalCaptureControl,
    ) -> Result<(), Self::Error> {
        let result = self.copy(frame).map_err(|e| e.to_string());
        self.shared.put(result);
        Ok(())
    }

    fn on_closed(&mut self) -> Result<(), Self::Error> {
        self.shared.put(Err("화면 수집이 끊겼습니다".to_owned()));
        Ok(())
    }
}

pub(super) struct Watch {
    control: Option<CaptureControl<Handler, Failure>>,
    shared: Arc<Shared>,
}

/// `id` 모니터의 `region`(모니터 안에 있어야 한다)을 계속 받기 시작한다.
pub(super) fn start(id: MonitorId, region: Rect, max_fps: u32) -> Result<Watch, CaptureError> {
    let monitor = Monitor::enumerate()
        .map_err(|e| CaptureError::Failed(e.to_string()))?
        .into_iter()
        // 식별 번호는 모니터 손잡이(HMONITOR)의 아래 32비트다.
        .find(|m| m.as_raw_hmonitor() as usize as u32 == id.0)
        .ok_or(CaptureError::MonitorNotFound(id))?;
    // 옛 윈도우에 없는 설정은 건드리지 않는다. 켜져 있지 않은 설정을 요청하면 수집이 실패한다.
    let supported = |check: Result<bool, _>| matches!(check, Ok::<_, Failure>(true));
    let cursor =
        if supported(GraphicsCaptureApi::is_cursor_settings_supported().map_err(Into::into)) {
            CursorCaptureSettings::WithoutCursor
        } else {
            CursorCaptureSettings::Default
        };
    // 캡처 중이라는 노란 테두리를 끈다(Windows 11).
    let border =
        if supported(GraphicsCaptureApi::is_border_settings_supported().map_err(Into::into)) {
            DrawBorderSettings::WithoutBorder
        } else {
            DrawBorderSettings::Default
        };
    let interval = if supported(
        GraphicsCaptureApi::is_minimum_update_interval_supported().map_err(Into::into),
    ) {
        MinimumUpdateIntervalSettings::Custom(Duration::from_secs(1) / max_fps.max(1))
    } else {
        MinimumUpdateIntervalSettings::Default
    };
    let shared = Arc::new(Shared::default());
    let settings = Settings::new(
        monitor,
        cursor,
        border,
        SecondaryWindowSettings::Default,
        interval,
        DirtyRegionSettings::Default,
        ColorFormat::Bgra8,
        (Arc::clone(&shared), region),
    );
    let control = Handler::start_free_threaded(settings).map_err(failed)?;
    Ok(Watch {
        control: Some(control),
        shared,
    })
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
        if let Some(control) = self.control.take()
            && let Err(e) = control.stop()
        {
            eprintln!("화면 수집을 멈추지 못했습니다: {e}");
        }
    }
}
