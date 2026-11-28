//! 캡처·녹화 영역 위에 띄우는 창(테두리, 조작 단추)에 함께 쓰는 일.

use std::sync::mpsc::channel;
use std::time::Duration;

use kcapture_core::selection::{Size, image_to_view};
use kcapture_core::{MonitorInfo, Rect};
use tauri::{AppHandle, LogicalPosition, Manager, WebviewWindow};

/// 맞바꾸기가 끝나기를 기다리는 최대 시간.
const SWAP_WAIT: Duration = Duration::from_millis(1500);

/// 영역의 화면 좌표(모니터 기준). 픽셀과 화면 좌표의 변환은 core의 함수를 쓴다.
pub fn region_in_view(info: &MonitorInfo, rect: Rect) -> (f64, f64, f64, f64) {
    let image = Size {
        w: info.width,
        h: info.height,
    };
    let view = info.logical_size();
    let corner = (
        u32::try_from(rect.x).unwrap_or(0),
        u32::try_from(rect.y).unwrap_or(0),
    );
    let (x, y) = image_to_view(corner, view, image);
    let (w, h) = image_to_view((rect.w, rect.h), view, image);
    (x, y, w, h)
}

/// 선택 창을 감추면서 `shown` 창들을 같은 화면 갱신에 보이게 한다.
pub fn swap(app: &AppHandle, selectors: Vec<String>, shown: [&'static str; 2]) {
    let (done, wait) = channel();
    let handle = app.clone();
    let result = app.run_on_main_thread(move || {
        let windows = selectors
            .iter()
            .map(|label| (label.as_str(), 0.0))
            .chain(shown.map(|label| (label, 1.0)));
        for (label, alpha) in windows {
            if let Some(window) = handle.get_webview_window(label) {
                set_alpha(&window, alpha);
            }
        }
        // 기다리기를 끝냈으면 받는 쪽이 없어도 된다.
        let _ = done.send(());
    });
    match result {
        Ok(()) => {
            let _ = wait.recv_timeout(SWAP_WAIT);
        }
        Err(e) => eprintln!("화면을 맞바꾸지 못했습니다: {e}"),
    }
}

/// 메인 스레드에서만 부른다.
fn set_alpha(window: &WebviewWindow, alpha: f64) {
    #[cfg(target_os = "macos")]
    if let Ok(pointer) = window.ns_window() {
        // SAFETY: 살아 있는 창의 NSWindow이며 호출하는 쪽이 메인 스레드다.
        unsafe { kcapture_platform::set_window_alpha(pointer, alpha) };
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (window, alpha);
}

/// 창을 안 보이게 둔 채 높이를 정하고 원하는 위치에 다시 놓는다. `above_menu_bar`가 없으면
/// 메뉴 막대 아래에 둔다.
pub fn raise(
    window: &WebviewWindow,
    at: LogicalPosition<f64>,
    above_menu_bar: Option<u16>,
) -> tauri::Result<()> {
    let target = window.clone();
    window.run_on_main_thread(move || {
        // 그려지기 전과 맞바꾸기 전에는 보이지 않는다.
        set_alpha(&target, 0.0);
        #[cfg(target_os = "macos")]
        if let Ok(pointer) = target.ns_window() {
            // SAFETY: 방금 만든 창의 NSWindow이며 메인 스레드에서 실행 중이다.
            unsafe {
                match above_menu_bar {
                    Some(layer) => kcapture_platform::raise_above_menu_bar(pointer, layer),
                    None => kcapture_platform::place_below_menu_bar(pointer),
                }
            }
        }
        #[cfg(not(target_os = "macos"))]
        let _ = above_menu_bar;
        if let Err(e) = target.set_position(at) {
            eprintln!("창 위치를 맞추지 못했습니다: {e}");
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn region_uses_physical_to_view_conversion() {
        let info = MonitorInfo {
            id: kcapture_core::MonitorId(1),
            width: 3000,
            height: 1800,
            scale: 2.0,
            is_primary: true,
            is_builtin: true,
            origin: (0.0, 0.0),
        };
        let rect = Rect {
            x: 200,
            y: 100,
            w: 800,
            h: 600,
        };
        assert_eq!(region_in_view(&info, rect), (100.0, 50.0, 400.0, 300.0));
    }
}
