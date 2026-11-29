//! 프로그램이 두 번 실행되지 않게 한다.

/// 살아 있는 동안 이 프로그램이 하나뿐임을 표시한다.
pub struct Instance(());

/// 먼저 실행 중인 것이 없으면 표시를 돌려주고, 있으면 `None`이다.
///
/// macOS는 같은 앱을 다시 열어도 새로 실행하지 않으므로 늘 표시를 준다. 윈도우의 표시는 프로그램이
/// 끝날 때 OS가 지운다.
pub fn single_instance() -> Option<Instance> {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
        use windows::Win32::System::Threading::CreateMutexW;
        use windows::core::w;

        // SAFETY: 이름 있는 표시를 만들 뿐이다. 손잡이는 프로그램이 끝날 때까지 닫지 않는다.
        let made = unsafe { CreateMutexW(None, false, w!("Local\\KCapture-running")) };
        // SAFETY: 바로 앞 호출의 결과를 읽는다.
        let existed = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        // 만들지 못하면 실행을 막지 않는다.
        if made.is_ok() && existed {
            return None;
        }
    }
    Some(Instance(()))
}
