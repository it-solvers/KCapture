//! 스크린샷: 화면 수집 공통 인터페이스, OS별 구현, 이미지 저장.

mod crop;
mod error;
pub mod fake;
#[cfg(target_os = "linux")]
mod linux;
mod load;
#[cfg(target_os = "macos")]
mod macos;
mod save;
#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
mod unsupported;
mod watch;
#[cfg(windows)]
mod windows;

use kcapture_core::{CaptureTarget, Frame, MonitorInfo};

pub use crop::{crop, thumbnail};
pub use error::CaptureError;
pub use load::{LoadError, image_size, load_image};
pub use save::{SaveError, save_new, save_rows_new, to_bmp};
pub use watch::FrameSource;

/// 화면 한 장을 찍는 공통 인터페이스.
pub trait ScreenCapturer {
    /// 연결된 모니터 목록. 주 모니터가 맨 앞에 온다.
    fn monitors(&self) -> Result<Vec<MonitorInfo>, CaptureError>;

    /// 대상을 한 장 찍는다. 커서는 넣지 않고, 크기는 물리 픽셀 그대로다.
    fn grab(&self, target: &CaptureTarget) -> Result<Frame, CaptureError>;

    /// 대상을 계속 찍는다. 화면이 바뀔 때마다 새 프레임을 준다.
    ///
    /// 커서와 이 프로그램의 창은 넣지 않는다. 돌려받은 값을 버리면 수집이 끝난다.
    fn watch(&self, target: &CaptureTarget) -> Result<Box<dyn FrameSource>, CaptureError>;

    /// [`ScreenCapturer::watch`]와 같되 1초에 받는 최대 프레임 수를 정한다. 영상 녹화에 쓴다.
    ///
    /// 속도를 정할 수 없는 구현은 기본 속도로 받는다.
    fn watch_at(
        &self,
        target: &CaptureTarget,
        max_fps: u32,
    ) -> Result<Box<dyn FrameSource>, CaptureError> {
        let _ = max_fps;
        self.watch(target)
    }
}

/// 현재 OS의 화면 수집 구현을 돌려준다.
pub fn system_capturer() -> impl ScreenCapturer {
    #[cfg(target_os = "macos")]
    {
        macos::MacCapturer
    }
    #[cfg(target_os = "linux")]
    {
        linux::X11Capturer
    }
    #[cfg(windows)]
    {
        windows::WindowsCapturer::new()
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
    {
        unsupported::UnsupportedCapturer
    }
}
