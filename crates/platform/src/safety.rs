//! 녹화를 지키는 데 필요한 OS 기능: 남은 저장 공간, 화면 상태, 질문 창, 종료 가로채기.

#[cfg(not(windows))]
use std::path::Path;

/// 화면 하나의 지금 상태. 녹화 중에 값이 달라지면 연결이나 해상도가 바뀐 것이다.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DisplayState {
    /// 가로·세로 픽셀 수.
    pub pixels: (u64, u64),
    /// 화면 좌표의 위치와 크기.
    pub bounds: (f64, f64, f64, f64),
}

/// `path`가 있는 저장 장치의 남은 공간(바이트). 알 수 없으면 `None`이다.
#[cfg(unix)]
pub fn free_space(path: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;

    // 아직 만들지 않은 폴더면 있는 상위 폴더로 확인한다.
    let existing = path.ancestors().find(|p| p.exists())?;
    let text = std::ffi::CString::new(existing.as_os_str().as_bytes()).ok()?;
    // SAFETY: statvfs는 널로 끝나는 경로를 읽고, 0으로 채운 구조체에 결과를 쓴다.
    let stats = unsafe {
        let mut stats: libc::statvfs = std::mem::zeroed();
        (libc::statvfs(text.as_ptr(), &mut stats) == 0).then_some(stats)
    }?;
    #[allow(clippy::useless_conversion)] // 운영체제마다 필드의 크기가 다르다.
    Some(u64::from(stats.f_bavail).saturating_mul(u64::from(stats.f_frsize)))
}

#[cfg(windows)]
mod win;

#[cfg(windows)]
pub use win::{ask, display_state, free_space, guard_quit, is_asking, screen_unavailable};

/// OS가 끄기 전에 스스로 사용자에게 묻는지 여부. 참이면 프로그램은 질문 창을 띄우지 않고 끄기를
/// 멈추기만 한다. 윈도우의 끄기 화면은 프로그램의 창을 가리고 "취소/강제 종료"를 직접 묻는다.
pub const OS_ASKS_BEFORE_QUIT: bool = cfg!(windows);

/// 남은 공간. 이 운영체제에서는 아직 확인하지 않는다.
#[cfg(not(any(unix, windows)))]
pub fn free_space(_path: &Path) -> Option<u64> {
    None
}

#[cfg(target_os = "macos")]
mod mac {
    use std::ffi::{CStr, c_char, c_void};
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicBool, Ordering};

    use core_graphics::display::CGDisplay;
    use objc2::rc::autoreleasepool;
    use objc2::runtime::{AnyClass, AnyObject, Bool, Imp, Sel};
    use objc2::{class, msg_send, sel};

    use super::DisplayState;

    /// `NSAlertFirstButtonReturn`.
    const FIRST_BUTTON: isize = 1000;
    /// 질문 창의 높이. 녹화 화면보다 위에 둔다(`NSScreenSaverWindowLevel`).
    const ALERT_LEVEL: isize = 1000;
    /// `NSTerminateCancel`, `NSTerminateNow`.
    const TERMINATE: (usize, usize) = (0, 1);

    #[link(name = "AppKit", kind = "framework")]
    unsafe extern "C" {}

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGSessionCopyCurrentDictionary() -> *mut AnyObject;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFRelease(object: *const c_void);
    }

    pub fn display(id: u32) -> Option<DisplayState> {
        let display = CGDisplay::new(id);
        if !display.is_online() {
            return None;
        }
        let bounds = display.bounds();
        let mode = display.display_mode()?;
        Some(DisplayState {
            pixels: (mode.pixel_width(), mode.pixel_height()),
            bounds: (
                bounds.origin.x,
                bounds.origin.y,
                bounds.size.width,
                bounds.size.height,
            ),
        })
    }

    pub fn asleep(id: u32) -> bool {
        CGDisplay::new(id).is_asleep()
    }

    /// `text`로 만든 자동 해제 `NSString`.
    ///
    /// # Safety
    ///
    /// 자동 해제 목록 안에서 부르고, 그 안에서만 써야 한다.
    unsafe fn string(text: &str) -> *mut AnyObject {
        let text = std::ffi::CString::new(text.replace('\0', "")).unwrap_or_default();
        // SAFETY: 널로 끝나는 UTF-8 글을 복사해 만든다.
        unsafe { msg_send![class!(NSString), stringWithUTF8String: text.as_ptr()] }
    }

    pub fn locked() -> bool {
        autoreleasepool(|_| {
            // SAFETY: 돌려받은 사전은 우리가 해제한다. CFDictionary는 NSDictionary처럼 읽을 수
            // 있고, 값이 없으면 널이며 널에 보낸 boolValue는 거짓이다.
            unsafe {
                let session = CGSessionCopyCurrentDictionary();
                if session.is_null() {
                    return false;
                }
                let key = string("CGSSessionScreenIsLocked");
                let value: *mut AnyObject = msg_send![session, objectForKey: key];
                let locked = !value.is_null() && {
                    let flag: Bool = msg_send![value, boolValue];
                    flag.as_bool()
                };
                CFRelease(session.cast());
                locked
            }
        })
    }

    /// 질문 창이 답을 기다리는 중인지 여부.
    pub static ASKING: AtomicBool = AtomicBool::new(false);

    pub fn ask(title: &str, message: &str, buttons: &[&str]) -> Option<usize> {
        autoreleasepool(|_| {
            // SAFETY: 메인 스레드임을 확인한 뒤 AppKit의 공개 메서드를 문서의 형식대로 부른다.
            // alloc/init으로 만든 창은 마지막에 해제한다.
            unsafe {
                let main: Bool = msg_send![class!(NSThread), isMainThread];
                if !main.as_bool() {
                    return None;
                }
                let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
                let _: () = msg_send![app, activateIgnoringOtherApps: true];
                let alert: *mut AnyObject = msg_send![class!(NSAlert), new];
                let _: () = msg_send![alert, setMessageText: string(title)];
                let _: () = msg_send![alert, setInformativeText: string(message)];
                for button in buttons {
                    let _: *mut AnyObject = msg_send![alert, addButtonWithTitle: string(button)];
                }
                let window: *mut AnyObject = msg_send![alert, window];
                let _: () = msg_send![window, setLevel: ALERT_LEVEL];
                ASKING.store(true, Ordering::SeqCst);
                let answer: isize = msg_send![alert, runModal];
                ASKING.store(false, Ordering::SeqCst);
                let _: () = msg_send![alert, release];
                usize::try_from(answer - FIRST_BUTTON)
                    .ok()
                    .filter(|&i| i < buttons.len())
            }
        })
    }

    type QuitAnswer = Box<dyn Fn(bool) -> bool + Send + Sync>;
    static QUIT_ANSWER: OnceLock<QuitAnswer> = OnceLock::new();

    /// 지금 처리 중인 끝내기 요청에 이유(`kAEQuitReason`)가 붙어 있는지 본다. 로그아웃·재시동·
    /// 시스템 종료일 때만 붙고, Dock의 "종료"나 ⌘Q에는 없다.
    fn system_is_quitting() -> bool {
        autoreleasepool(|_| {
            // SAFETY: Foundation의 공개 메서드를 문서의 형식대로 부른다. 처리 중인 이벤트가
            // 없으면 nil이 오고, nil에 보낸 메시지는 nil을 돌려준다.
            unsafe {
                let manager: *mut AnyObject =
                    msg_send![class!(NSAppleEventManager), sharedAppleEventManager];
                let event: *mut AnyObject = msg_send![manager, currentAppleEvent];
                let keyword = u32::from_be_bytes(*b"why?");
                let reason: *mut AnyObject =
                    msg_send![event, attributeDescriptorForKeyword: keyword];
                !reason.is_null()
            }
        })
    }

    extern "C-unwind" fn should_terminate(
        _this: &AnyObject,
        _command: Sel,
        _app: *mut AnyObject,
    ) -> usize {
        let system = system_is_quitting();
        if QUIT_ANSWER.get().is_none_or(|answer| answer(system)) {
            TERMINATE.1
        } else {
            TERMINATE.0
        }
    }

    pub fn guard_quit(answer: QuitAnswer) -> bool {
        if QUIT_ANSWER.set(answer).is_err() {
            return false;
        }
        // SAFETY: 메인 스레드에서 부른다. 지금의 앱 대리자 클래스에 없는 메서드 하나를 더하며,
        // 함수의 형식은 `applicationShouldTerminate:`의 형식(`Q@:@`)과 같다. 대리자를 다시
        // 지정해 AppKit이 새 메서드를 알게 한다.
        unsafe {
            let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
            let delegate: *mut AnyObject = msg_send![app, delegate];
            let Some(delegate_ref) = delegate.as_ref() else {
                return false;
            };
            let class: *const AnyClass = delegate_ref.class();
            let imp: extern "C-unwind" fn(&AnyObject, Sel, *mut AnyObject) -> usize =
                should_terminate;
            let types: &CStr = c"Q@:@";
            let added = objc2::ffi::class_addMethod(
                class.cast_mut(),
                sel!(applicationShouldTerminate:),
                std::mem::transmute::<
                    extern "C-unwind" fn(&AnyObject, Sel, *mut AnyObject) -> usize,
                    Imp,
                >(imp),
                types.as_ptr().cast::<c_char>(),
            );
            let none: *mut AnyObject = std::ptr::null_mut();
            let _: () = msg_send![app, setDelegate: none];
            let _: () = msg_send![app, setDelegate: delegate];
            added.as_bool()
        }
    }

    pub fn sudden_termination(allowed: bool) {
        // SAFETY: 인자 없는 공개 메서드다. 끄고 켜는 횟수는 부르는 쪽이 맞춘다.
        unsafe {
            let process: *mut AnyObject = msg_send![class!(NSProcessInfo), processInfo];
            if allowed {
                let _: () = msg_send![process, enableSuddenTermination];
            } else {
                let _: () = msg_send![process, disableSuddenTermination];
            }
        }
    }
}

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::{ask, display_state, is_asking, screen_unavailable};

/// 화면의 지금 상태. 연결이 끊겼으면 `None`이다.
#[cfg(target_os = "macos")]
pub fn display_state(id: u32) -> Option<DisplayState> {
    mac::display(id)
}

/// 화면이 꺼졌거나(절전) 잠겨 있는지 여부.
#[cfg(target_os = "macos")]
pub fn screen_unavailable(id: u32) -> bool {
    mac::asleep(id) || mac::locked()
}

/// 질문 창을 띄우고 누른 버튼의 번호(0부터)를 돌려준다. 메인 스레드가 아니면 `None`이다.
#[cfg(target_os = "macos")]
pub fn ask(title: &str, message: &str, buttons: &[&str]) -> Option<usize> {
    mac::ask(title, message, buttons)
}

/// [`ask`]의 질문 창이 떠 있는지 여부. 그동안에는 화면 조작 스레드가 멈춰 있어, 화면에 대신
/// 그리는 것들이 갱신되지 않는다.
#[cfg(target_os = "macos")]
pub fn is_asking() -> bool {
    mac::ASKING.load(std::sync::atomic::Ordering::SeqCst)
}

/// 질문 창 여부. 이 운영체제에서는 질문 창이 없다.
#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
pub fn is_asking() -> bool {
    false
}

/// OS의 방식으로 프로그램을 끝내려 할 때 `answer`에 먼저 묻는다. 넘기는 값은 로그아웃·재시동·
/// 시스템 종료 때문이면 참, Dock의 "종료"처럼 이 프로그램만 끝내면 거짓이다. `answer`가
/// 거짓을 돌려주면 끝내기를 멈춘다. 메인 스레드에서 한 번만 부른다.
#[cfg(target_os = "macos")]
pub fn guard_quit(answer: Box<dyn Fn(bool) -> bool + Send + Sync>) -> bool {
    mac::guard_quit(answer)
}

/// OS가 묻지 않고 바로 끝내도 되는지 알린다. 거짓으로 부른 횟수만큼 참으로 되돌린다.
#[cfg(target_os = "macos")]
pub fn set_sudden_termination(allowed: bool) {
    mac::sudden_termination(allowed);
}

/// 화면 상태. 이 운영체제에서는 아직 확인하지 않는다.
#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
pub fn display_state(_id: u32) -> Option<DisplayState> {
    None
}

/// 화면 사용 가능 여부. 이 운영체제에서는 아직 확인하지 않는다.
#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
pub fn screen_unavailable(_id: u32) -> bool {
    false
}

/// 질문 창. 이 운영체제에서는 아직 지원하지 않는다.
#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
pub fn ask(_title: &str, _message: &str, _buttons: &[&str]) -> Option<usize> {
    None
}

/// 종료 가로채기. 이 운영체제에서는 아직 지원하지 않는다.
#[cfg(not(any(target_os = "macos", windows)))]
pub fn guard_quit(_answer: Box<dyn Fn(bool) -> bool + Send + Sync>) -> bool {
    false
}

/// 즉시 종료 허용. 이 운영체제에서는 할 일이 없다.
#[cfg(not(target_os = "macos"))]
pub fn set_sudden_termination(_allowed: bool) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_free_space_even_for_a_folder_not_made_yet() {
        let missing = std::env::temp_dir().join("kcapture-없는-폴더/안");
        if cfg!(unix) {
            assert!(free_space(&missing).is_some_and(|bytes| bytes > 0));
        }
    }
}
