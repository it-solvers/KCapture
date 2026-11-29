use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, S_OK, WPARAM};
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows::Win32::System::Shutdown::{ShutdownBlockReasonCreate, ShutdownBlockReasonDestroy};
use windows::Win32::System::StationsAndDesktops::{
    CloseDesktop, DESKTOP_CONTROL_FLAGS, DESKTOP_SWITCHDESKTOP, OpenInputDesktop,
};
use windows::Win32::UI::Controls::{
    TASKDIALOG_BUTTON, TASKDIALOG_NOTIFICATIONS, TASKDIALOGCONFIG, TDF_ALLOW_DIALOG_CANCELLATION,
    TDN_CREATED,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, HWND_TOPMOST, RegisterClassW, SWP_NOMOVE, SWP_NOSIZE,
    SetForegroundWindow, SetWindowPos, WINDOW_EX_STYLE, WM_QUERYENDSESSION, WNDCLASSW,
    WS_OVERLAPPED,
};
use windows::core::{BOOL, HRESULT, PCWSTR, s, w};

use super::DisplayState;
use crate::win_monitors;

/// 질문 창 첫 버튼의 번호. 닫기(Esc)의 번호와 겹치지 않는다.
const FIRST_BUTTON: i32 = 1000;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().filter(|&c| c != 0).chain([0]).collect()
}

/// `path`가 있는 저장 장치의 남은 공간(바이트). 알 수 없으면 `None`이다.
pub fn free_space(path: &Path) -> Option<u64> {
    // 아직 만들지 않은 폴더면 있는 상위 폴더로 확인한다.
    let existing = path.ancestors().find(|p| p.is_dir())?;
    let folder: Vec<u16> = existing.as_os_str().encode_wide().chain([0]).collect();
    let mut free = 0u64;
    // SAFETY: 0으로 끝나는 폴더 이름을 넘기고 결과를 받을 변수를 넘긴다.
    unsafe { GetDiskFreeSpaceExW(PCWSTR(folder.as_ptr()), Some(&mut free), None, None) }.ok()?;
    Some(free)
}

/// 화면의 지금 상태. 연결이 끊겼으면 `None`이다.
pub fn display_state(id: u32) -> Option<DisplayState> {
    win_monitors::all()
        .into_iter()
        .find(|m| m.id == id)
        .map(|m| {
            let (width, height) = (m.area.right - m.area.left, m.area.bottom - m.area.top);
            DisplayState {
                pixels: (width.max(0) as u64, height.max(0) as u64),
                bounds: (
                    f64::from(m.area.left),
                    f64::from(m.area.top),
                    f64::from(width),
                    f64::from(height),
                ),
            }
        })
}

/// 화면이 잠겨 있는지 여부. 잠금 화면에서는 입력을 받는 바탕 화면을 열 수 없다. 화면 절전은 알 수
/// 없다.
pub fn screen_unavailable(_id: u32) -> bool {
    // SAFETY: 지금 입력을 받는 바탕 화면을 열고 바로 닫는다.
    unsafe {
        match OpenInputDesktop(DESKTOP_CONTROL_FLAGS(0), false, DESKTOP_SWITCHDESKTOP) {
            Ok(desktop) => {
                let _ = CloseDesktop(desktop);
                false
            }
            Err(_) => true,
        }
    }
}

static ASKING: AtomicBool = AtomicBool::new(false);

/// [`ask`]의 질문 창이 떠 있는지 여부.
pub fn is_asking() -> bool {
    ASKING.load(Ordering::SeqCst)
}

/// 질문 창이 만들어지면 녹화 화면보다 위로 올린다.
unsafe extern "system" fn on_dialog(
    window: HWND,
    message: TASKDIALOG_NOTIFICATIONS,
    _: WPARAM,
    _: LPARAM,
    _: isize,
) -> HRESULT {
    if message == TDN_CREATED {
        // SAFETY: 방금 만들어진 질문 창의 순서만 바꾼다.
        unsafe {
            let _ = SetWindowPos(
                window,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE,
            );
            let _ = SetForegroundWindow(window);
        }
    }
    S_OK
}

type TaskDialog =
    unsafe extern "system" fn(*const TASKDIALOGCONFIG, *mut i32, *mut i32, *mut BOOL) -> HRESULT;

/// 윈도우의 작업 대화 상자 함수. 새 모양 부품(comctl32 6판)에만 있어 실행 중에 찾는다.
fn task_dialog() -> Option<TaskDialog> {
    // SAFETY: 시스템 라이브러리에서 이름으로 함수를 찾고, 문서의 형식으로 바꾼다.
    unsafe {
        let library = LoadLibraryW(w!("comctl32.dll")).ok()?;
        let found = GetProcAddress(library, s!("TaskDialogIndirect"))?;
        Some(std::mem::transmute::<
            unsafe extern "system" fn() -> isize,
            TaskDialog,
        >(found))
    }
}

/// 질문 창을 띄우고 누른 버튼의 번호(0부터)를 돌려준다. 닫았거나 띄우지 못하면 `None`이다.
pub fn ask(title: &str, message: &str, buttons: &[&str]) -> Option<usize> {
    let show = task_dialog()?;
    let (window_title, heading, content) = (wide("K캡처"), wide(title), wide(message));
    let labels: Vec<Vec<u16>> = buttons.iter().map(|b| wide(b)).collect();
    let list: Vec<TASKDIALOG_BUTTON> = (FIRST_BUTTON..)
        .zip(&labels)
        .map(|(id, label)| TASKDIALOG_BUTTON {
            nButtonID: id,
            pszButtonText: PCWSTR(label.as_ptr()),
        })
        .collect();
    let config = TASKDIALOGCONFIG {
        cbSize: size_of::<TASKDIALOGCONFIG>() as u32,
        dwFlags: TDF_ALLOW_DIALOG_CANCELLATION,
        pszWindowTitle: PCWSTR(window_title.as_ptr()),
        pszMainInstruction: PCWSTR(heading.as_ptr()),
        pszContent: PCWSTR(content.as_ptr()),
        cButtons: list.len() as u32,
        pButtons: list.as_ptr(),
        pfCallback: Some(on_dialog),
        ..Default::default()
    };
    let mut pressed = 0;
    ASKING.store(true, Ordering::SeqCst);
    // SAFETY: 설정과 그 안의 글·버튼 목록은 함수가 돌아올 때까지 살아 있다.
    let result = unsafe {
        show(
            &config,
            &mut pressed,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    ASKING.store(false, Ordering::SeqCst);
    result.ok().ok()?;
    usize::try_from(pressed - FIRST_BUTTON)
        .ok()
        .filter(|&i| i < buttons.len())
}

type QuitAnswer = Box<dyn Fn(bool) -> bool + Send + Sync>;
static QUIT_ANSWER: OnceLock<QuitAnswer> = OnceLock::new();

unsafe extern "system" fn quit_window(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message == WM_QUERYENDSESSION {
        let allow = QUIT_ANSWER.get().is_none_or(|answer| answer(true));
        // SAFETY: 이 스레드가 만든 창에 끄기를 멈추는 이유를 달거나 지운다.
        unsafe {
            if allow {
                let _ = ShutdownBlockReasonDestroy(window);
            } else {
                let _ = ShutdownBlockReasonCreate(
                    window,
                    w!("화면을 녹화하는 중입니다. 취소하면 녹화를 계속합니다."),
                );
            }
        }
        return LRESULT(isize::from(allow));
    }
    // SAFETY: 받은 값을 그대로 기본 처리에 넘긴다.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

/// 로그아웃·다시 시작·시스템 종료 때 `answer`에 먼저 묻는다. `answer`가 거짓을 돌려주면 끄기를
/// 멈추고, 윈도우가 이유를 보여 주며 취소할지 강제로 끌지 묻는다. 화면 조작 스레드에서 한 번만
/// 부른다.
pub fn guard_quit(answer: QuitAnswer) -> bool {
    if QUIT_ANSWER.set(answer).is_err() {
        return false;
    }
    // SAFETY: 보이지 않는 창 하나를 만든다. 이 스레드의 메시지 처리가 프로그램이 끝날 때까지
    // 이 창의 메시지를 전달한다.
    unsafe {
        let Ok(module) = GetModuleHandleW(None) else {
            return false;
        };
        let class = w!("KCaptureQuit");
        let definition = WNDCLASSW {
            lpfnWndProc: Some(quit_window),
            hInstance: module.into(),
            lpszClassName: class,
            ..Default::default()
        };
        RegisterClassW(&definition);
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class,
            w!("K캡처"),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(module.into()),
            None::<*const c_void>,
        )
        .is_ok()
    }
}
