//! 마우스 클릭 감지·합성 보조 함수.
use crate::Res;
use core_foundation::runloop::{kCFRunLoopDefaultMode, CFRunLoop};
use core_graphics::display::CGDisplay;
use core_graphics::event::{
    CGEvent, CGEventTap, CGEventTapLocation, CGEventTapOptions, CGEventTapPlacement, CGEventType,
    CGMouseButton, CallbackResult,
};
use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};
use core_graphics::geometry::CGPoint;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGPreflightListenEventAccess() -> bool;
    fn CGEventSourceButtonState(state: i32, button: u32) -> bool;
}

/// 입력 모니터링 권한이 있는지 묻지 않고 확인한다.
pub fn listen_access() -> bool {
    // SAFETY: 인자가 없는 조회 함수다.
    unsafe { CGPreflightListenEventAccess() }
}

/// 왼쪽(0) 또는 오른쪽(1) 버튼이 눌려 있는지 확인한다.
pub fn button_down(button: u32) -> bool {
    // SAFETY: 0은 세션 전체의 합친 입력 상태를 뜻한다.
    unsafe { CGEventSourceButtonState(0, button) }
}

/// 현재 커서 위치(모니터 왼쪽 위 기준, 점 단위).
pub fn cursor_position() -> Res<CGPoint> {
    let source = CGEventSource::new(CGEventSourceStateID::CombinedSessionState)
        .map_err(|()| "입력 소스 생성 실패")?;
    Ok(CGEvent::new(source)
        .map_err(|()| "커서 조회 실패")?
        .location())
}

/// 시험 창(아래 기준 400,400 / 600x400)의 가운데로 커서를 옮기고 그 위치를 돌려준다.
pub fn warp_to_panel() -> Res<CGPoint> {
    let mode = CGDisplay::main()
        .display_mode()
        .ok_or("화면 모드 조회 실패")?;
    let center = CGPoint::new(700.0, mode.height() as f64 - 600.0);
    CGDisplay::warp_mouse_cursor_position(center).map_err(|e| format!("커서 이동 실패: {e}"))?;
    Ok(center)
}

/// 지정 위치에 클릭 한 번을 합성한다(손쉬운 사용 권한 필요).
pub fn click(at: CGPoint, right: bool) -> Res<()> {
    let (down, up, button) = if right {
        (
            CGEventType::RightMouseDown,
            CGEventType::RightMouseUp,
            CGMouseButton::Right,
        )
    } else {
        (
            CGEventType::LeftMouseDown,
            CGEventType::LeftMouseUp,
            CGMouseButton::Left,
        )
    };
    for kind in [down, up] {
        let source = CGEventSource::new(CGEventSourceStateID::HIDSystemState)
            .map_err(|()| "입력 소스 생성 실패")?;
        CGEvent::new_mouse_event(source, kind, at, button)
            .map_err(|()| "클릭 생성 실패")?
            .post(CGEventTapLocation::HID);
        std::thread::sleep(Duration::from_millis(80));
    }
    Ok(())
}

/// 듣기 전용 이벤트 탭으로 `seconds`초 동안 눌림 수를 센다. 탭 생성 실패면 `None`.
pub fn count_with_tap(seconds: u64) -> Option<u32> {
    let count = AtomicU32::new(0);
    CGEventTap::with_enabled(
        CGEventTapLocation::Session,
        CGEventTapPlacement::HeadInsertEventTap,
        CGEventTapOptions::ListenOnly,
        vec![CGEventType::LeftMouseDown, CGEventType::RightMouseDown],
        |_, _, _| {
            count.fetch_add(1, Ordering::Relaxed);
            CallbackResult::Keep
        },
        || {
            let start = Instant::now();
            while start.elapsed() < Duration::from_secs(seconds) {
                // SAFETY: 시스템이 제공하는 상수 문자열을 읽는다.
                let mode = unsafe { kCFRunLoopDefaultMode };
                CFRunLoop::run_in_mode(mode, Duration::from_millis(100), false);
            }
        },
    )
    .ok()?;
    Some(count.load(Ordering::Relaxed))
}

/// 버튼 상태를 5ms마다 확인해 `seconds`초 동안 눌림 수를 센다.
pub fn count_with_polling(seconds: u64) -> u32 {
    let start = Instant::now();
    let mut was = [false; 2];
    let mut count = 0;
    while start.elapsed() < Duration::from_secs(seconds) {
        for (button, prev) in was.iter_mut().enumerate() {
            let now = button_down(button as u32);
            count += u32::from(now && !*prev);
            *prev = now;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    count
}
