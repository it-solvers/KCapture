use std::ffi::c_void;

/// 창을 메뉴 막대보다 위에 올린다. 안내 덮개나 캡처 테두리처럼 화면 위치를 정확히 맞출 때 쓴다.
/// `layer`가 큰 창이 위에 놓인다.
///
/// # Safety
///
/// `window`는 살아 있는 `NSWindow`를 가리켜야 하고, 화면 조작(메인) 스레드에서 불러야 한다.
#[cfg(target_os = "macos")]
pub unsafe fn raise_above_menu_bar(window: *mut c_void, layer: u8) {
    use objc2::msg_send;
    use objc2::runtime::AnyObject;

    /// `NSStatusWindowLevel`. 메뉴 막대(24)보다 한 단계 위다.
    const LEVEL: isize = 25;

    if window.is_null() {
        return;
    }
    // SAFETY: 호출자가 살아 있는 NSWindow와 메인 스레드를 보장한다.
    unsafe {
        let window = window.cast::<AnyObject>();
        let _: () = msg_send![window, setLevel: LEVEL + isize::from(layer)];
    }
}

/// 창을 메뉴 막대보다 위에 올린다. 이 운영체제에서는 할 일이 없다.
///
/// # Safety
///
/// 포인터를 사용하지 않는다.
#[cfg(not(target_os = "macos"))]
pub unsafe fn raise_above_menu_bar(_window: *mut c_void, _layer: u8) {}

/// 창의 불투명도를 바꾼다(0은 안 보임, 1은 그대로). 한 번의 화면 갱신에 여러 창을 맞바꿀 때 쓴다.
///
/// # Safety
///
/// `window`는 살아 있는 `NSWindow`를 가리켜야 하고, 화면 조작(메인) 스레드에서 불러야 한다.
#[cfg(target_os = "macos")]
pub unsafe fn set_window_alpha(window: *mut c_void, alpha: f64) {
    use objc2::msg_send;
    use objc2::runtime::AnyObject;

    if window.is_null() {
        return;
    }
    // SAFETY: 호출자가 살아 있는 NSWindow와 메인 스레드를 보장한다.
    unsafe {
        let window = window.cast::<AnyObject>();
        let _: () = msg_send![window, setAlphaValue: alpha];
    }
}

/// 창의 불투명도를 바꾼다. 이 운영체제에서는 할 일이 없다.
///
/// # Safety
///
/// 포인터를 사용하지 않는다.
#[cfg(not(target_os = "macos"))]
pub unsafe fn set_window_alpha(_window: *mut c_void, _alpha: f64) {}

/// 창을 보통 창과 Dock보다 위, 메뉴 막대 바로 아래에 둔다. 메뉴 막대의 밝기를 바꾸지 않는
/// 덮개에 쓴다.
///
/// # Safety
///
/// `window`는 살아 있는 `NSWindow`를 가리켜야 하고, 화면 조작(메인) 스레드에서 불러야 한다.
#[cfg(target_os = "macos")]
pub unsafe fn place_below_menu_bar(window: *mut c_void) {
    use objc2::msg_send;
    use objc2::runtime::AnyObject;

    /// `NSMainMenuWindowLevel`(24)보다 한 단계 아래다.
    const LEVEL: isize = 23;

    if window.is_null() {
        return;
    }
    // SAFETY: 호출자가 살아 있는 NSWindow와 메인 스레드를 보장한다.
    unsafe {
        let window = window.cast::<AnyObject>();
        let _: () = msg_send![window, setLevel: LEVEL];
    }
}

/// 창을 메뉴 막대 아래에 둔다. 이 운영체제에서는 할 일이 없다.
///
/// # Safety
///
/// 포인터를 사용하지 않는다.
#[cfg(not(target_os = "macos"))]
pub unsafe fn place_below_menu_bar(_window: *mut c_void) {}
