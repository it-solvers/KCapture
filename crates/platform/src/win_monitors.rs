//! 윈도우의 모니터 목록과 배율.

use windows::Win32::Foundation::{LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, HDC, HMONITOR};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::core::BOOL;

/// 배율 1의 DPI(1인치의 점 수).
const BASE_DPI: f64 = 96.0;

/// 모니터 하나.
pub(crate) struct Monitor {
    /// 식별 번호. 모니터 손잡이(HMONITOR)의 아래 32비트이며 화면 수집의 번호와 같다.
    pub id: u32,
    /// 실제 픽셀 위치.
    pub area: RECT,
    /// 화면 배율.
    pub scale: f64,
}

/// 모니터의 화면 배율. 읽지 못하면 1이다.
pub(crate) fn scale_of(monitor: HMONITOR) -> f64 {
    let (mut x, mut y) = (0, 0);
    // SAFETY: 받은 모니터 손잡이와 값을 돌려받을 두 변수를 넘긴다.
    let read = unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y) };
    if read.is_ok() && x > 0 {
        f64::from(x) / BASE_DPI
    } else {
        1.0
    }
}

unsafe extern "system" fn collect(
    monitor: HMONITOR,
    _: HDC,
    area: *mut RECT,
    list: LPARAM,
) -> BOOL {
    // SAFETY: `all`이 넘긴 목록의 주소이고, 열거가 끝날 때까지 살아 있다. `area`는 윈도우가 준
    // 모니터의 위치다.
    unsafe {
        let list = &mut *(list.0 as *mut Vec<Monitor>);
        if let Some(area) = area.as_ref() {
            list.push(Monitor {
                id: monitor.0 as usize as u32,
                area: *area,
                scale: scale_of(monitor),
            });
        }
    }
    true.into()
}

/// 연결된 모니터 목록. 읽지 못하면 비어 있다.
pub(crate) fn all() -> Vec<Monitor> {
    let mut list: Vec<Monitor> = Vec::new();
    // SAFETY: 열거하는 동안에만 목록의 주소를 쓴다.
    let done =
        unsafe { EnumDisplayMonitors(None, None, Some(collect), LPARAM(&raw mut list as isize)) };
    if !done.as_bool() {
        list.clear();
    }
    list
}
