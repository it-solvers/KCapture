//! 권한 확인과 시스템 설정 열기.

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
    use block2::RcBlock;
    use objc2::runtime::{AnyObject, Bool};
    use objc2::{class, msg_send};

    #[link(name = "ApplicationServices", kind = "framework")]
    unsafe extern "C" {
        fn AXIsProcessTrusted() -> u8;
    }

    #[link(name = "AVFoundation", kind = "framework")]
    unsafe extern "C" {
        static AVMediaTypeAudio: *const AnyObject;
    }

    /// `AVAuthorizationStatusNotDetermined`.
    const NOT_DETERMINED: isize = 0;
    /// `AVAuthorizationStatusAuthorized`.
    const AUTHORIZED: isize = 3;

    pub fn accessibility() -> bool {
        // SAFETY: 인자가 없고 현재 프로세스의 상태만 돌려주는 시스템 함수다.
        unsafe { AXIsProcessTrusted() != 0 }
    }

    fn microphone_status() -> isize {
        // SAFETY: AVMediaTypeAudio는 AVFoundation이 제공하는 상수 문자열이고,
        // authorizationStatusForMediaType:는 NSInteger를 돌려주며 권한을 요청하지 않는다.
        unsafe {
            msg_send![
                class!(AVCaptureDevice),
                authorizationStatusForMediaType: AVMediaTypeAudio
            ]
        }
    }

    pub fn microphone() -> bool {
        microphone_status() == AUTHORIZED
    }

    /// 아직 묻지 않았으면 OS의 허용 안내를 띄우고 `true`를 돌려준다.
    ///
    /// 앱 묶음의 Info.plist에 `NSMicrophoneUsageDescription`이 있어야 한다.
    pub fn ask_microphone() -> bool {
        if microphone_status() != NOT_DETERMINED {
            return false;
        }
        // 결과는 안내 화면이 다시 앞에 올 때 상태를 읽어 반영한다.
        let done = RcBlock::new(|_granted: Bool| {});
        // SAFETY: requestAccessForMediaType:completionHandler:는 BOOL 하나를 받는 블록을
        // 복사해 보관하므로 호출 뒤에 `done`이 사라져도 된다.
        unsafe {
            let _: () = msg_send![
                class!(AVCaptureDevice),
                requestAccessForMediaType: AVMediaTypeAudio,
                completionHandler: &*done
            ];
        }
        true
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
/// 마이크를 아직 묻지 않았으면 설정을 여는 대신 허용 안내를 띄운다.
#[cfg(target_os = "macos")]
pub fn open_permission_settings(permission: Permission) -> Result<(), OpenError> {
    if permission == Permission::Microphone && mac::ask_microphone() {
        return Ok(());
    }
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

/// 권한이 허용되어 있는지 여부. 윈도우와 리눅스(X11)는 프로그램이 따로 허용받지 않는다. 윈도우 설정에서
/// 마이크를 막았으면 녹음을 시작할 때 오류가 난다.
#[cfg(not(target_os = "macos"))]
pub fn is_granted(_permission: Permission) -> bool {
    cfg!(any(windows, target_os = "linux"))
}

/// 윈도우 설정의 마이크 화면을 연다. 다른 항목은 윈도우에서 허용받지 않는다.
#[cfg(windows)]
pub fn open_permission_settings(permission: Permission) -> Result<(), OpenError> {
    match permission {
        // 이 컴퓨터의 설정을 여는 주소이며 네트워크를 쓰지 않는다.
        Permission::Microphone => crate::open::open_target("ms-settings:privacy-microphone"),
        _ => Err(std::io::Error::from(std::io::ErrorKind::Unsupported).into()),
    }
}

/// 시스템 설정의 해당 권한 화면을 연다. 이 운영체제에서는 아직 지원하지 않는다.
#[cfg(not(any(target_os = "macos", windows)))]
pub fn open_permission_settings(_permission: Permission) -> Result<(), OpenError> {
    Err(std::io::Error::from(std::io::ErrorKind::Unsupported).into())
}
