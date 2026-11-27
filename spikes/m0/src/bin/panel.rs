//! 시험 대상 창: 자홍색 패널을 띄운다. 인자: 유지 초, 선택 `none`(공유 제외 속성).
use m0::Res;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSColor,
    NSFloatingWindowLevel, NSWindow, NSWindowSharingType, NSWindowStyleMask,
};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use std::io::Write;
use std::time::Duration;

fn main() -> Res<()> {
    let mut args = std::env::args().skip(1);
    let seconds: u64 = args.next().unwrap_or_else(|| "10".into()).parse()?;
    let hide = args.next().as_deref() == Some("none");

    let mtm = MainThreadMarker::new().ok_or("주 스레드가 아님")?;
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    let rect = NSRect::new(NSPoint::new(400.0, 400.0), NSSize::new(600.0, 400.0));
    // SAFETY: 주 스레드에서 새 창을 만들며, 아래에서 해제 시 자동 반환을 끈다.
    let window = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            rect,
            NSWindowStyleMask::Borderless,
            NSBackingStoreType::Buffered,
            false,
        )
    };
    // SAFETY: Retained가 수명을 관리하므로 닫을 때의 해제를 끈다.
    unsafe { window.setReleasedWhenClosed(false) };
    window.setBackgroundColor(Some(&NSColor::colorWithSRGBRed_green_blue_alpha(
        1.0, 0.0, 1.0, 1.0,
    )));
    window.setHasShadow(false);
    window.setLevel(NSFloatingWindowLevel);
    if hide {
        window.setSharingType(NSWindowSharingType::None);
    }
    window.orderFrontRegardless();
    println!("{}", window.windowNumber());
    std::io::stdout().flush()?;

    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(seconds));
        std::process::exit(0);
    });
    app.run();
    Ok(())
}
