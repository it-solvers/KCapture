use std::thread;
use std::time::Duration;

use x11rb::connection::Connection;
use x11rb::protocol::xproto::{BUTTON_PRESS_EVENT, BUTTON_RELEASE_EVENT, ConnectionExt as _};
use x11rb::protocol::xtest::ConnectionExt as _;

use super::InputError;
use crate::x11::x11;

/// X11에서 아래로 굴리는 휠 한 칸은 5번 버튼이다.
const WHEEL_DOWN: u8 = 5;
/// 휠 한 칸에 내려간다고 보는 픽셀(배율 1). 프로그램마다 달라 크게 잡아, 덜 내려가는 쪽으로 둔다.
const NOTCH: f64 = 120.0;

fn failed() -> InputError {
    InputError("X11 화면에 연결할 수 없습니다")
}

/// 지금 마우스 위치(화면 좌표).
pub fn pointer_position() -> Result<(f64, f64), InputError> {
    let x = x11().ok_or_else(failed)?;
    let ((px, py), _) = x.pointer().ok_or_else(failed)?;
    let scale = x.scale();
    Ok((f64::from(px) / scale, f64::from(py) / scale))
}

/// 마우스를 화면 좌표 `point`로 옮긴다.
pub fn warp_pointer(point: (f64, f64)) -> Result<(), InputError> {
    let x = x11().ok_or_else(failed)?;
    let scale = x.scale();
    let at = |v: f64| (v * scale).round() as i16;
    x.connection
        .warp_pointer(x11rb::NONE, x.root, 0, 0, 0, 0, at(point.0), at(point.1))
        .map_err(|_| failed())?;
    x.connection.flush().map_err(|_| failed())
}

/// `points`(화면 좌표)만큼 내려가는 데 돌릴 휠 칸 수.
fn notches(points: i32) -> u32 {
    (f64::from(points.max(0)) / NOTCH).floor().max(1.0) as u32
}

/// 마우스가 있는 곳의 화면을 `points`만큼 아래로 스크롤한다.
pub fn scroll_down(points: i32) -> Result<(), InputError> {
    let x = x11().ok_or_else(failed)?;
    for _ in 0..notches(points) {
        for kind in [BUTTON_PRESS_EVENT, BUTTON_RELEASE_EVENT] {
            x.connection
                .xtest_fake_input(kind, WHEEL_DOWN, x11rb::CURRENT_TIME, x.root, 0, 0, 0)
                .map_err(|_| InputError("스크롤 입력이 막혔습니다"))?;
        }
        x.connection.flush().map_err(|_| failed())?;
        // 한꺼번에 보내면 일부를 건너뛰는 프로그램이 있다.
        thread::sleep(Duration::from_millis(15));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounds_down_but_always_moves() {
        assert_eq!(notches(0), 1);
        assert_eq!(notches(119), 1);
        assert_eq!(notches(500), 4);
    }
}
