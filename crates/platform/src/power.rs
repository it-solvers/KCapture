//! 녹화하는 동안 컴퓨터와 화면이 스스로 잠들지 않게 한다.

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
/// 사용자가 직접 재우거나 노트북 뚜껑을 닫아서 생기는 잠자기는 막지 않는다. macOS가 아니면
/// 아무것도 하지 않는다.
pub struct KeepAwake {
    #[cfg(target_os = "macos")]
    activity: Retained<AnyObject>,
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

    /// 이 운영체제에서는 아직 막지 않는다.
    #[cfg(not(target_os = "macos"))]
    pub fn new(_reason: &str) -> Self {
        Self {}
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
