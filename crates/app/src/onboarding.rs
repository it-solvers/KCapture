//! 처음 실행 안내: 설정 안내, 권한 안내, 화면 안내 투어(코치 마크).

use kcapture_core::settings::{Onboarding, SettingChange, Settings};
use kcapture_platform::{Permission, is_granted};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

use crate::overlay_window::fit_screen;
use crate::{gui, settings_window};

/// 설정 안내와 권한 안내 창 이름.
const WELCOME: &str = "welcome";
/// 화면 안내 투어 창 이름.
const TOUR: &str = "tour";

/// 저장해 둔 진행 상태에 맞는 안내를 연다.
pub fn start(app: &AppHandle, state: Onboarding) {
    match state {
        Onboarding::Welcome | Onboarding::Permission => open_welcome(app),
        Onboarding::Tour => open_tour(app),
        Onboarding::Done => {}
    }
}

fn open_welcome(app: &AppHandle) {
    let app = app.clone();
    // 창은 화면 조작 스레드를 막지 않는 곳에서 만든다.
    std::thread::spawn(move || {
        if let Some(window) = app.get_webview_window(WELCOME) {
            let _ = window.set_focus();
            return;
        }
        let (width, height) = fit_screen(&app, 560.0, 720.0);
        let built =
            WebviewWindowBuilder::new(&app, WELCOME, WebviewUrl::App("welcome.html".into()))
                .title("K캡처 처음 실행 안내")
                .inner_size(width, height)
                .resizable(false)
                .center()
                .build();
        match built {
            Ok(window) => {
                let _ = window.set_focus();
            }
            Err(e) => gui::report_error(&app, &format!("처음 실행 안내를 열지 못했습니다: {e}")),
        }
    });
}

/// 주 모니터를 덮는 투명한 창에 화면 안내를 띄운다.
fn open_tour(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        if let Err(e) = build_tour(&app) {
            gui::report_error(&app, &format!("화면 안내를 열지 못했습니다: {e}"));
        }
    });
}

fn build_tour(app: &AppHandle) -> tauri::Result<()> {
    if let Some(window) = app.get_webview_window(TOUR) {
        return window.set_focus();
    }
    let (width, height) = app.primary_monitor()?.map_or((1280.0, 800.0), |m| {
        let size = m.size().to_logical::<f64>(m.scale_factor());
        (size.width, size.height)
    });
    let window = WebviewWindowBuilder::new(app, TOUR, WebviewUrl::App("tour.html".into()))
        .title("K캡처 화면 안내")
        .position(0.0, 0.0)
        .inner_size(width, height)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .accept_first_mouse(true)
        .build()?;
    let target = window.clone();
    window.run_on_main_thread(move || {
        #[cfg(target_os = "macos")]
        if let Ok(pointer) = target.ns_window() {
            // SAFETY: 방금 만든 창의 NSWindow이며 메인 스레드에서 실행 중이다.
            unsafe { kcapture_platform::raise_above_menu_bar(pointer, 0) };
        }
        // 위치는 창 높이를 올린 뒤에 다시 맞춘다.
        let _ = target.set_position(tauri::LogicalPosition::new(0.0, 0.0));
        let _ = target.set_focus();
    })
}

/// 권한 하나의 상태.
#[derive(Serialize)]
pub struct Permissions {
    screen: bool,
    accessibility: bool,
    microphone: bool,
}

/// 안내 창에 그릴 값.
#[derive(Serialize)]
pub struct WelcomeView {
    state: Onboarding,
    folder: String,
    /// (기능 이름, 단축키 표기)
    hotkeys: Vec<(&'static str, String)>,
    permissions: Permissions,
}

fn hotkeys(settings: &Settings) -> Vec<(&'static str, String)> {
    let keys = &settings.hotkeys;
    [
        ("영역 선택 캡처", &keys.region_capture),
        ("전체 화면 캡처", &keys.full_screen_capture),
        ("고정 크기 캡처", &keys.fixed_size_capture),
        ("스크롤 캡처 시작·끝내기", &keys.scroll_capture),
        ("영상 녹화 시작·정지", &keys.record),
        ("녹화 일시정지·계속", &keys.pause_record),
        ("캡처 목록 열기", &keys.open_library),
    ]
    .map(|(name, key)| (name, kcapture_platform::shortcut_label(key)))
    .into()
}

/// 안내 창의 내용.
#[tauri::command]
pub fn welcome_view() -> Result<WelcomeView, String> {
    let settings = settings_window::load()?;
    Ok(WelcomeView {
        state: settings.onboarding,
        folder: settings_window::save_folder(&settings)?,
        hotkeys: hotkeys(&settings),
        permissions: Permissions {
            screen: is_granted(Permission::ScreenCapture),
            accessibility: is_granted(Permission::Accessibility),
            microphone: is_granted(Permission::Microphone),
        },
    })
}

/// 진행 상태를 저장하고 다음 화면으로 간다.
#[tauri::command]
pub fn onboarding_go(
    app: AppHandle,
    window: WebviewWindow,
    state: Onboarding,
) -> Result<(), String> {
    settings_window::store(SettingChange::Onboarding(state))?;
    match state {
        Onboarding::Welcome | Onboarding::Permission => {}
        Onboarding::Tour => {
            window.destroy().map_err(|e| e.to_string())?;
            open_tour(&app);
        }
        Onboarding::Done => window.destroy().map_err(|e| e.to_string())?,
    }
    Ok(())
}

/// 화면에서 보내는 권한 이름.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PermissionName {
    Screen,
    Accessibility,
    Microphone,
}

/// 시스템 설정의 권한 화면을 연다.
#[tauri::command(async)]
pub fn permission_open(name: PermissionName) -> Result<(), String> {
    let permission = match name {
        PermissionName::Screen => Permission::ScreenCapture,
        PermissionName::Accessibility => Permission::Accessibility,
        PermissionName::Microphone => Permission::Microphone,
    };
    kcapture_platform::open_permission_settings(permission).map_err(|e| e.to_string())
}

/// 권한을 적용하기 위해 앱을 다시 시작한다. 다시 켜지면 화면 안내부터 이어진다.
#[tauri::command]
pub fn app_restart(app: AppHandle) -> Result<(), String> {
    settings_window::store(SettingChange::Onboarding(Onboarding::Tour))?;
    app.restart()
}

/// 화면 안내에 그릴 값. 좌표는 안내 창 안의 화면 좌표다.
#[derive(Serialize)]
pub struct TourView {
    /// 메뉴 막대 아이콘의 (왼쪽, 위, 가로, 세로). 알 수 없으면 `None`.
    icon: Option<(f64, f64, f64, f64)>,
    hotkeys: Vec<(&'static str, String)>,
}

/// 화면 안내의 내용.
#[tauri::command]
pub fn tour_view(window: WebviewWindow) -> Result<TourView, String> {
    let settings = settings_window::load()?;
    let scale = window.scale_factor().map_err(|e| e.to_string())?;
    let icon = window
        .app_handle()
        .tray_by_id("main")
        .and_then(|tray| tray.rect().ok().flatten())
        .map(|rect| {
            let position = rect.position.to_logical::<f64>(scale);
            let size = rect.size.to_logical::<f64>(scale);
            (position.x, position.y, size.width, size.height)
        });
    Ok(TourView {
        icon,
        hotkeys: hotkeys(&settings),
    })
}

/// 설정 화면에서 화면 안내를 다시 연다.
#[tauri::command]
pub fn tour_replay(app: AppHandle) {
    open_tour(&app);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_all_hotkeys() {
        let list = hotkeys(&Settings::default());
        assert_eq!(list.len(), 7);
        assert_eq!(list[6].0, "캡처 목록 열기");
    }
}
