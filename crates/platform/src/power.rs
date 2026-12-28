//! 녹화하는 동안 컴퓨터와 화면이 스스로 잠들지 않게 한다.

#[cfg(windows)]
use windows::Win32::System::Power::{
    ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, EXECUTION_STATE,
    SetThreadExecutionState,
};

#[cfg(target_os = "macos")]
use objc2::rc::{Retained, autoreleasepool};
#[cfg(target_os = "macos")]
use objc2::runtime::AnyObject;
#[cfg(target_os = "macos")]
use objc2::{class, msg_send};

/// `NSActivityIdleDisplaySleepDisabled`: 쓰지 않아도 화면을 끄지 않는다.
#[cfg(target_os = "macos")]
const KEEP_DISPLAY: u64 = 1 << 40;
/// `NSActivityUserInitiated`: 사용자가 시킨 일이므로 쓰지 않아도 컴퓨터를 재우지 않는다.
#[cfg(target_os = "macos")]
const USER_INITIATED: u64 = 0x00FF_FFFF;

/// 살아 있는 동안 입력이 없어도 컴퓨터가 잠자기에 들어가거나 화면이 꺼지지 않게 한다.
///
/// 사용자가 직접 재우거나 노트북 뚜껑을 닫아서 생기는 잠자기는 막지 않는다. 윈도우의 요청은
/// 스레드에 매이므로 만든 스레드에서 버려야 한다.
pub struct KeepAwake {
    #[cfg(target_os = "macos")]
    activity: Retained<AnyObject>,
    // 다른 스레드로 넘길 수 없게 한다.
    #[cfg(windows)]
    _thread: std::marker::PhantomData<*const ()>,
    // 살아 있는 동안 잠자기를 막는 도우미 프로그램.
    #[cfg(target_os = "linux")]
    inhibitor: Option<std::process::Child>,
}

impl KeepAwake {
    /// 잠자기를 막기 시작한다. `reason`은 OS의 전원 기록에 남는 이유다.
    #[cfg(target_os = "macos")]
    pub fn new(reason: &str) -> Self {
        let text = std::ffi::CString::new(reason.replace('\0', "")).unwrap_or_default();
        let activity = autoreleasepool(|_| {
            // SAFETY: Foundation의 공개 메서드를 문서의 형식대로 부른다. 돌려받은 활동 표시는
            // 끝낼 때까지 붙들어 둔다.
            unsafe {
                let reason: *mut AnyObject =
                    msg_send![class!(NSString), stringWithUTF8String: text.as_ptr()];
                let process: *mut AnyObject = msg_send![class!(NSProcessInfo), processInfo];
                msg_send![
                    process,
                    beginActivityWithOptions: USER_INITIATED | KEEP_DISPLAY,
                    reason: reason
                ]
            }
        });
        Self { activity }
    }

    /// 잠자기를 막기 시작한다. 윈도우는 이유를 남기지 않는다.
    #[cfg(windows)]
    pub fn new(_reason: &str) -> Self {
        request(ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED);
        Self {
            _thread: std::marker::PhantomData,
        }
    }

    /// 잠자기를 막기 시작한다. 우분투의 `gnome-session-inhibit`를 실행해 둔다.
    #[cfg(target_os = "linux")]
    pub fn new(reason: &str) -> Self {
        let inhibitor = std::process::Command::new("gnome-session-inhibit")
            .args([
                "--app-id",
                "kcapture",
                "--inhibit",
                "idle:suspend",
                "--reason",
            ])
            .arg(reason)
            .arg("--inhibit-only")
            .spawn()
            .map_err(|e| eprintln!("잠자기를 막지 못했습니다: {e}"))
            .ok();
        Self { inhibitor }
    }

    /// 이 운영체제에서는 아직 막지 않는다.
    #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
    pub fn new(_reason: &str) -> Self {
        Self {}
    }
}

#[cfg(windows)]
fn request(state: EXECUTION_STATE) {
    // SAFETY: 값 하나를 받아 이 스레드의 전원 요청을 바꾼다.
    if unsafe { SetThreadExecutionState(state) }.0 == 0 {
        eprintln!("잠자기 막기 요청이 거절되었습니다");
    }
}

#[cfg(windows)]
impl Drop for KeepAwake {
    fn drop(&mut self) {
        request(ES_CONTINUOUS);
    }
}

#[cfg(target_os = "linux")]
impl Drop for KeepAwake {
    fn drop(&mut self) {
        if let Some(mut child) = self.inhibitor.take() {
            // 이미 끝났으면 실패해도 된다.
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

#[cfg(target_os = "macos")]
impl Drop for KeepAwake {
    fn drop(&mut self) {
        autoreleasepool(|_| {
            // SAFETY: `new`에서 받은 활동 표시를 한 번만 끝낸다.
            unsafe {
                let process: *mut AnyObject = msg_send![class!(NSProcessInfo), processInfo];
                let _: () = msg_send![process, endActivity: &*self.activity];
            }
        });
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    /// 이 프로세스가 OS에 걸어 둔 전원 요청의 줄.
    fn assertions() -> String {
        let output = std::process::Command::new("/usr/bin/pmset")
            .args(["-g", "assertions"])
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
            .unwrap_or_default();
        let mine = format!("pid {}(", std::process::id());
        output.lines().filter(|l| l.contains(&mine)).collect()
    }

    #[test]
    fn holds_off_system_and_display_sleep_only_while_alive() {
        let awake = KeepAwake::new("KCapture test");
        let held = assertions();
        assert!(held.contains("PreventUserIdleSystemSleep"), "{held}");
        assert!(held.contains("PreventUserIdleDisplaySleep"), "{held}");
        drop(awake);
        let left = assertions();
        assert!(!left.contains("KCapture test"), "{left}");
    }
}
