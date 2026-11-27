//! macOS 권한 확인과 시스템 설정 열기.

use crate::OpenError;

/// 앱이 쓰는 권한.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Permission {
    /// 화면 녹화(필수).
    ScreenCapture,
    /// 손쉬운 사용(자동 스크롤, 선택).
    Accessibility,
    /// 마이크(선택).
    Microphone,
}

#[cfg(target_os = "macos")]
mod mac {
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};

    #[link(name = "ApplicationServices", kind = "framework")]
    unsafe extern "C" {
        fn AXIsProcessTrusted() -> u8;
    }

    #[link(name = "AVFoundation", kind = "framework")]
    unsafe extern "C" {
        static AVMediaTypeAudio: *const AnyObject;
    }

    /// `AVAuthorizationStatusAuthorized`.
    const AUTHORIZED: isize = 3;

    pub fn accessibility() -> bool {
        // SAFETY: 인자가 없고 현재 프로세스의 상태만 돌려주는 시스템 함수다.
        unsafe { AXIsProcessTrusted() != 0 }
    }

    pub fn microphone() -> bool {
        // SAFETY: AVMediaTypeAudio는 AVFoundation이 제공하는 상수 문자열이고,
        // authorizationStatusForMediaType:는 NSInteger를 돌려주며 권한을 요청하지 않는다.
        unsafe {
            let status: isize = msg_send![
                class!(AVCaptureDevice),
                authorizationStatusForMediaType: AVMediaTypeAudio
            ];
            status == AUTHORIZED
        }
    }
}

/// 권한이 허용되어 있는지 여부. 확인만 하며 허용 안내를 띄우지 않는다.
#[cfg(target_os = "macos")]
pub fn is_granted(permission: Permission) -> bool {
    match permission {
        Permission::ScreenCapture => core_graphics::access::ScreenCaptureAccess.preflight(),
        Permission::Accessibility => mac::accessibility(),
        Permission::Microphone => mac::microphone(),
    }
}

/// 시스템 설정의 해당 권한 화면을 연다.
///
/// 화면 녹화는 먼저 허용을 요청해 목록에 앱이 나타나게 한다.
#[cfg(target_os = "macos")]
pub fn open_permission_settings(permission: Permission) -> Result<(), OpenError> {
    let pane = match permission {
        Permission::ScreenCapture => {
            core_graphics::access::ScreenCaptureAccess.request();
            "Privacy_ScreenCapture"
        }
        Permission::Accessibility => "Privacy_Accessibility",
        Permission::Microphone => "Privacy_Microphone",
    };
    // 이 컴퓨터의 시스템 설정을 여는 주소이며 네트워크를 쓰지 않는다.
    crate::open::open_target(&format!(
        "x-apple.systempreferences:com.apple.preference.security?{pane}"
    ))
}

/// 권한이 허용되어 있는지 여부. 이 운영체제에서는 아직 확인하지 않는다.
#[cfg(not(target_os = "macos"))]
pub fn is_granted(_permission: Permission) -> bool {
    false
}

/// 시스템 설정의 해당 권한 화면을 연다. 이 운영체제에서는 아직 지원하지 않는다.
#[cfg(not(target_os = "macos"))]
pub fn open_permission_settings(_permission: Permission) -> Result<(), OpenError> {
    Err(std::io::Error::from(std::io::ErrorKind::Unsupported).into())
}
