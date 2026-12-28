//! 마우스 위치 옮기기와 스크롤 입력 보내기. 맥은 손쉬운 사용 권한이 필요하다.
//!
//! 좌표는 `MonitorInfo::origin`과 같은 화면 좌표(배율 적용 전)다. 윈도우는 실제 픽셀을 그 점이
//! 놓인 모니터의 배율로 나눈 값이다.

/// 입력을 보내지 못했을 때의 오류.
#[derive(Debug, thiserror::Error)]
#[error("스크롤 입력을 보내지 못했습니다. 직접 스크롤해 주세요: {0}")]
pub struct InputError(&'static str);

#[cfg(target_os = "macos")]
mod mac {
    use core_graphics::display::CGDisplay;
    use core_graphics::event::{CGEvent, CGEventTapLocation, ScrollEventUnit};
    use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};
    use core_graphics::geometry::CGPoint;

    use super::InputError;

    fn source() -> Result<CGEventSource, InputError> {
        CGEventSource::new(CGEventSourceStateID::HIDSystemState)
            .map_err(|()| InputError("입력 원본을 만들 수 없습니다"))
    }

    pub fn position() -> Result<(f64, f64), InputError> {
        let event = CGEvent::new(source()?).map_err(|()| InputError("위치를 읽을 수 없습니다"))?;
        let point = event.location();
        Ok((point.x, point.y))
    }

    pub fn warp(point: (f64, f64)) -> Result<(), InputError> {
        CGDisplay::warp_mouse_cursor_position(CGPoint::new(point.0, point.1))
            .map_err(|_| InputError("마우스를 옮길 수 없습니다"))?;
        // 옮긴 직후 마우스 움직임이 잠시 무시되지 않게 한다.
        CGDisplay::associate_mouse_and_mouse_cursor_position(true)
            .map_err(|_| InputError("마우스를 옮길 수 없습니다"))
    }

    pub fn scroll_down(points: i32) -> Result<(), InputError> {
        // 휠 값이 음수면 아래로 내려간다.
        let event = CGEvent::new_scroll_event(source()?, ScrollEventUnit::PIXEL, 1, -points, 0, 0)
            .map_err(|()| InputError("스크롤 입력을 만들 수 없습니다"))?;
        event.post(CGEventTapLocation::HID);
        Ok(())
    }
}

#[cfg(windows)]
mod win;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::{pointer_position, scroll_down, warp_pointer};

/// 지금 마우스 위치(OS 화면 좌표, 배율 적용 전).
#[cfg(target_os = "macos")]
pub fn pointer_position() -> Result<(f64, f64), InputError> {
    mac::position()
}

#[cfg(windows)]
pub use win::{pointer_position, scroll_down, warp_pointer};

/// 마우스를 `point`로 옮긴다.
#[cfg(target_os = "macos")]
pub fn warp_pointer(point: (f64, f64)) -> Result<(), InputError> {
    mac::warp(point)
}

/// 마우스가 있는 곳의 화면을 `points`만큼 아래로 스크롤한다.
#[cfg(target_os = "macos")]
pub fn scroll_down(points: i32) -> Result<(), InputError> {
    mac::scroll_down(points)
}

/// 지금 마우스 위치. 이 운영체제에서는 아직 지원하지 않는다.
#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
pub fn pointer_position() -> Result<(f64, f64), InputError> {
    Err(InputError("이 운영체제에서는 지원하지 않습니다"))
}

/// 마우스를 옮긴다. 이 운영체제에서는 아직 지원하지 않는다.
#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
pub fn warp_pointer(_point: (f64, f64)) -> Result<(), InputError> {
    Err(InputError("이 운영체제에서는 지원하지 않습니다"))
}

/// 아래로 스크롤한다. 이 운영체제에서는 아직 지원하지 않는다.
#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
pub fn scroll_down(_points: i32) -> Result<(), InputError> {
    Err(InputError("이 운영체제에서는 지원하지 않습니다"))
}
