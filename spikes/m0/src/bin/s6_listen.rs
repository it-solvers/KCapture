//! 시험 6-가: 세 가지 클릭 감지 방법이 현재 권한에서 몇 번을 받는지 센다.
//! 인자: 초(기본 8). 결과는 표준 출력으로 낸다.
use block2::RcBlock;
use m0::{input, Res};
use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy, NSEvent, NSEventMask};
use std::io::Write;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

fn main() -> Res<()> {
    let seconds: u64 = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "8".into())
        .parse()?;
    println!("입력 모니터링 권한(사전 확인): {}", input::listen_access());

    let mtm = MainThreadMarker::new().ok_or("주 스레드가 아님")?;
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    let monitor_count = Arc::new(AtomicU32::new(0));
    let c = monitor_count.clone();
    let block = RcBlock::new(move |_: NonNull<NSEvent>| {
        c.fetch_add(1, Ordering::Relaxed);
    });
    let monitor = NSEvent::addGlobalMonitorForEventsMatchingMask_handler(
        NSEventMask::LeftMouseDown | NSEventMask::RightMouseDown,
        &block,
    );
    println!("NSEvent 전역 감시 등록: {}", monitor.is_some());
    std::io::stdout().flush()?;

    let tap = std::thread::spawn(move || input::count_with_tap(seconds));
    let poll = std::thread::spawn(move || input::count_with_polling(seconds));
    std::thread::spawn(move || {
        let tap = tap.join().ok().flatten();
        let poll = poll.join().ok();
        println!("이벤트 탭(듣기 전용): {tap:?} (None은 생성 실패)");
        println!("버튼 상태 반복 확인: {poll:?}");
        println!(
            "NSEvent 전역 감시: {}",
            monitor_count.load(Ordering::Relaxed)
        );
        std::process::exit(0);
    });
    app.run();
    Ok(())
}
