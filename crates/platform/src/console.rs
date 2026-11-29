//! 창 프로그램으로 만든 윈도우 실행 파일의 명령줄 출력.

/// 이 프로그램을 부른 명령 창이 있으면 출력을 그 창에 잇는다. 윈도우가 아니면 할 일이 없다.
pub fn attach_parent_console() {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn AttachConsole(process: u32) -> i32;
            fn GetStdHandle(handle: u32) -> *mut std::ffi::c_void;
        }
        /// `ATTACH_PARENT_PROCESS`.
        const PARENT: u32 = u32::MAX;
        /// `STD_OUTPUT_HANDLE`.
        const OUTPUT: u32 = -11i32 as u32;
        // SAFETY: 숫자 하나를 받아 이미 가진 출력 통로를 돌려줄 뿐이다.
        // 결과를 파일이나 다른 프로그램으로 보내라고 부른 경우에는 그 통로를 그대로 쓴다.
        if !unsafe { GetStdHandle(OUTPUT) }.is_null() {
            return;
        }
        // SAFETY: 숫자 하나를 받는 시스템 함수다. 부른 명령 창이 없으면 실패하고 아무것도
        // 바뀌지 않는다.
        unsafe {
            AttachConsole(PARENT);
        }
    }
}
