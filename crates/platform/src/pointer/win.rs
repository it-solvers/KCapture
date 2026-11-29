use windows::Win32::Foundation::{POINT, RECT};
use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromPoint};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_WHEEL, MOUSEINPUT, SendInput,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, SPI_GETWHEELSCROLLLINES, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SetCursorPos,
    SystemParametersInfoW,
};

use super::InputError;
use crate::win_monitors::{self, scale_of};

/// 윈도우에서 휠을 한 칸 돌릴 때 움직이는 줄 수의 기본값.
const DEFAULT_LINES: u32 = 3;

/// 지금 마우스 위치(화면 좌표).
pub fn pointer_position() -> Result<(f64, f64), InputError> {
    let mut at = POINT::default();
    // SAFETY: 위치를 돌려받을 변수를 넘긴다.
    unsafe { GetCursorPos(&mut at) }.map_err(|_| InputError("위치를 읽을 수 없습니다"))?;
    // SAFETY: 점 하나로 가장 가까운 모니터를 찾는다.
    let scale = scale_of(unsafe { MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST) });
    Ok((f64::from(at.x) / scale, f64::from(at.y) / scale))
}

/// 화면 좌표 `point`의 실제 픽셀 위치. 어느 모니터에도 없으면 `None`.
fn physical(monitors: &[(RECT, f64)], point: (f64, f64)) -> Option<(i32, i32)> {
    monitors.iter().find_map(|(area, scale)| {
        let at = (
            (point.0 * scale).round() as i32,
            (point.1 * scale).round() as i32,
        );
        (at.0 >= area.left && at.0 < area.right && at.1 >= area.top && at.1 < area.bottom)
            .then_some(at)
    })
}

/// 마우스를 화면 좌표 `point`로 옮긴다.
pub fn warp_pointer(point: (f64, f64)) -> Result<(), InputError> {
    let list: Vec<(RECT, f64)> = win_monitors::all()
        .iter()
        .map(|m| (m.area, m.scale))
        .collect();
    let (x, y) = physical(&list, point).ok_or(InputError("옮길 위치가 화면 밖입니다"))?;
    // SAFETY: 화면 안의 좌표를 넘긴다.
    unsafe { SetCursorPos(x, y) }.map_err(|_| InputError("마우스를 옮길 수 없습니다"))
}

/// 휠 한 칸에 움직이는 줄 수. 사용자가 윈도우 설정에서 바꿀 수 있다.
fn wheel_lines() -> u32 {
    let mut lines = DEFAULT_LINES;
    // SAFETY: 줄 수를 돌려받을 u32의 주소를 넘기며 설정을 바꾸지 않는다.
    let read = unsafe {
        SystemParametersInfoW(
            SPI_GETWHEELSCROLLLINES,
            0,
            Some((&raw mut lines).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    // 0(스크롤 끔)이나 "한 화면씩"(아주 큰 값)이면 기본값으로 계산한다.
    if read.is_ok() && (1..=100).contains(&lines) {
        lines
    } else {
        DEFAULT_LINES
    }
}

/// `points`(화면 좌표)만큼 내려가는 휠 값. 브라우저는 한 칸(120)에 약 100을 내려가므로 1.2배를
/// 보낸다. 메모장처럼 덜 내려가는 프로그램은 겹침이 늘 뿐이다. 줄 수를 늘린 컴퓨터에서는 그만큼
/// 줄인다.
fn wheel_amount(points: i32, lines: u32) -> i32 {
    let scaled = i64::from(points) * 6 * i64::from(DEFAULT_LINES) / (5 * i64::from(lines.max(1)));
    i32::try_from(scaled).unwrap_or(i32::MAX).max(1)
}

/// 마우스가 있는 곳의 화면을 `points`만큼 아래로 스크롤한다.
pub fn scroll_down(points: i32) -> Result<(), InputError> {
    // 휠 값이 음수면 아래로 내려간다.
    let amount = -wheel_amount(points, wheel_lines());
    let input = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                mouseData: amount as u32,
                dwFlags: MOUSEEVENTF_WHEEL,
                ..Default::default()
            },
        },
    };
    // SAFETY: 값이 채워진 입력 하나와 그 크기를 넘긴다.
    let sent = unsafe { SendInput(&[input], size_of::<INPUT>() as i32) };
    if sent == 1 {
        Ok(())
    } else {
        Err(InputError("스크롤 입력이 막혔습니다"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_monitor_that_holds_the_point() {
        let area = |left, right| RECT {
            left,
            top: 0,
            right,
            bottom: 1000,
        };
        let list = [(area(0, 2000), 2.0), (area(2000, 3000), 1.0)];
        assert_eq!(physical(&list, (500.0, 100.0)), Some((1000, 200)));
        assert_eq!(physical(&list, (2500.0, 100.0)), Some((2500, 100)));
        assert_eq!(physical(&list, (9000.0, 100.0)), None);
    }

    #[test]
    fn wheel_shrinks_when_more_lines_move() {
        assert_eq!(wheel_amount(60, 3), 72);
        assert_eq!(wheel_amount(60, 6), 36);
        assert_eq!(wheel_amount(1, 100), 1);
    }
}
