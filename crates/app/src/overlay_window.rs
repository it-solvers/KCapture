//! 캡처·녹화 영역 위에 띄우는 창(테두리, 조작 버튼)에 함께 쓰는 일.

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
    #[cfg(target_os = "linux")]
    if let Ok(gtk_window) = window.gtk_window() {
        use gtk::prelude::WidgetExt;
        gtk_window.set_opacity(alpha);
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    let _ = (window, alpha);
}

/// 우분투의 창 관리자는 보통 창을 상단 표시줄 아래로 밀어낸다. 테두리와 버튼 창은 창 관리자를
/// 거치지 않게(override-redirect) 바꿔 원하는 자리에 그대로 놓는다.
#[cfg(target_os = "linux")]
fn unmanaged(window: &WebviewWindow) {
    use gtk::prelude::{GtkWindowExt, WidgetExt};

    let Ok(gtk_window) = window.gtk_window() else {
        return;
    };
    gtk_window.set_accept_focus(false);
    // 이미 보이는 창은 숨겼다가 다시 보여야 적용된다.
    gtk_window.hide();
    gtk_window.realize();
    if let Some(surface) = gtk_window.window() {
        surface.set_override_redirect(true);
    }
    gtk_window.show();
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
        #[cfg(target_os = "linux")]
        {
            unmanaged(&target);
            // 테두리 창은 다시 보인 뒤에도 클릭을 아래 창으로 넘겨야 한다.
            if target.label().ends_with("-border")
                && let Err(e) = target.set_ignore_cursor_events(true)
            {
                eprintln!("테두리 창을 클릭에서 빼지 못했습니다: {e}");
            }
        }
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
        // 윈도우는 이 창들을 화면 수집에서 뺀다. 맥은 수집할 때 앱 전체를 뺀다.
        #[cfg(windows)]
        if let Err(e) = target.set_content_protected(true) {
            eprintln!("창을 캡처에서 빼지 못했습니다: {e}");
        }
        if let Err(e) = target.set_position(at) {
            eprintln!("창 위치를 맞추지 못했습니다: {e}");
        }
    })
}

/// 일반 창의 크기. 작은 화면에서는 작업 영역(작업 표시줄·메뉴 막대를 뺀 곳) 안에 들어오게 줄인다.
pub fn fit_screen(app: &AppHandle, width: f64, height: f64) -> (f64, f64) {
    let area = app.primary_monitor().ok().flatten().map(|m| {
        let size = m.work_area().size.to_logical::<f64>(m.scale_factor());
        (size.width, size.height)
    });
    match area {
        Some(area) => within(area, (width, height)),
        None => (width, height),
    }
}

/// 작업 영역 `area` 안에 제목 막대까지 들어가는 창 크기.
fn within(area: (f64, f64), size: (f64, f64)) -> (f64, f64) {
    /// 창의 제목 막대와 테두리가 차지하는 높이.
    const FRAME: f64 = 40.0;
    (size.0.min(area.0), size.1.min(area.1 - FRAME))
}

/// 윈도우의 화면 좌표(실제 픽셀). `at`은 모니터 왼쪽 위에서 잰 화면 좌표(배율 적용 전)다.
#[cfg_attr(not(windows), allow(dead_code))]
fn physical(info: &MonitorInfo, at: (f64, f64)) -> (i32, i32) {
    let on = |origin: f64, offset: f64| ((origin + offset) * info.scale).round() as i32;
    (on(info.origin.0, at.0), on(info.origin.1, at.1))
}

/// 만든 창을 `info` 모니터의 `at`에 `size`(둘 다 배율 적용 전) 크기로 맞춘다.
///
/// 윈도우는 모니터마다 배율이 다를 수 있어 실제 픽셀로 다시 놓는다. 다른 운영체제는 창을 만들 때
/// 준 위치를 그대로 쓴다.
pub fn pin(
    window: &WebviewWindow,
    info: &MonitorInfo,
    at: (f64, f64),
    size: (f64, f64),
) -> tauri::Result<()> {
    #[cfg(windows)]
    {
        let (x, y) = physical(info, at);
        // 먼저 옮겨야 크기가 그 모니터의 배율로 정해진다.
        window.set_position(tauri::PhysicalPosition::new(x, y))?;
        let scaled = |v: f64| (v * info.scale).round() as u32;
        window.set_size(tauri::PhysicalSize::new(scaled(size.0), scaled(size.1)))?;
    }
    // 모니터를 덮는 창(영역 선택)은 전체 화면으로 해야 상단 표시줄까지 덮는다.
    #[cfg(target_os = "linux")]
    if window.label().ends_with("-border") {
        window.set_position(tauri::LogicalPosition::new(info.origin.0, info.origin.1))?;
        window.set_size(tauri::LogicalSize::new(size.0, size.1))?;
    } else if at == (0.0, 0.0) && size == info.logical_size() {
        window.set_position(tauri::LogicalPosition::new(info.origin.0, info.origin.1))?;
        window.set_fullscreen(true)?;
    }
    #[cfg(not(windows))]
    let _ = (window, info, at, size);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_fit_inside_a_small_screen() {
        assert_eq!(within((1109.0, 712.0), (560.0, 720.0)), (560.0, 672.0));
        assert_eq!(within((1920.0, 1040.0), (880.0, 720.0)), (880.0, 720.0));
    }

    #[test]
    fn windows_position_returns_to_physical_pixels() {
        // 실제 픽셀 (-2560, 120)에 있는 배율 1.25 모니터.
        let info = MonitorInfo {
            id: kcapture_core::MonitorId(2),
            width: 2560,
            height: 1440,
            scale: 1.25,
            is_primary: false,
            is_builtin: false,
            origin: (-2560.0 / 1.25, 120.0 / 1.25),
        };
        assert_eq!(physical(&info, (0.0, 0.0)), (-2560, 120));
        assert_eq!(physical(&info, (100.0, 40.0)), (-2435, 170));
    }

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
