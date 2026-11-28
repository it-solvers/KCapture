//! 메뉴 막대 아이콘과 전역 단축키(F10).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use anyhow::Context;
use kcapture_capture::{ScreenCapturer, system_capturer};
use kcapture_core::CaptureTarget;
use kcapture_core::settings::{HotkeySettings, Settings, default_config_path};
use tauri::Manager;
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{App, AppHandle};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

use crate::cli::ShotOptions;
use crate::select::{self, StartMode};
use crate::{gui, library_window, notify, onboarding, scroll_window, settings_window};

/// 메뉴나 알림 창이 사라진 뒤에 화면을 찍도록 기다리는 시간.
const SETTLE: Duration = Duration::from_millis(200);

/// 메뉴와 단축키로 하는 일.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    Region,
    FullScreen,
    FixedSize,
    Scroll,
    Record,
    Library,
    Settings,
    Quit,
}

/// 메뉴 한 줄. `None`은 구분선이다.
type Entry = Option<(Action, &'static str, &'static str)>;

/// 화면 설계서의 메뉴 순서. (일, 식별자, 이름)
const MENU: [Entry; 11] = [
    Some((Action::Region, "region", "영역 선택 캡처")),
    Some((Action::FullScreen, "full", "전체 화면 캡처")),
    Some((Action::FixedSize, "fixed", "고정 크기 캡처…")),
    None,
    Some((Action::Scroll, "scroll", "스크롤 캡처")),
    Some((Action::Record, "record", "영상 녹화 시작")),
    None,
    Some((Action::Library, "library", "캡처 목록 열기…")),
    None,
    Some((Action::Settings, "settings", "설정…")),
    Some((Action::Quit, "quit", "K캡처 종료")),
];

impl Action {
    /// 아직 만들지 않은 기능은 흐리게 표시하고 단축키도 잡지 않는다.
    fn available(self) -> bool {
        matches!(
            self,
            Self::Region
                | Self::FullScreen
                | Self::FixedSize
                | Self::Scroll
                | Self::Library
                | Self::Settings
                | Self::Quit
        )
    }

    fn hotkey(self, keys: &HotkeySettings) -> Option<&str> {
        match self {
            Self::Region => Some(&keys.region_capture),
            Self::FullScreen => Some(&keys.full_screen_capture),
            Self::FixedSize => Some(&keys.fixed_size_capture),
            Self::Scroll => Some(&keys.scroll_capture),
            Self::Record => Some(&keys.record),
            Self::Library => Some(&keys.open_library),
            Self::Settings => Some("CmdOrCtrl+,"),
            Self::Quit => Some("CmdOrCtrl+Q"),
        }
    }

    /// 다른 프로그램을 쓰는 중에도 받는 단축키인지 여부.
    fn is_global(self) -> bool {
        !matches!(self, Self::Settings | Self::Quit)
    }
}

/// 메뉴에 보여 주는 최근 파일 수.
const RECENT: usize = 2;
const RECENT_PREFIX: &str = "recent:";

/// 영역 선택 캡처를 시작한다. 목록 화면의 단추에서 쓴다.
pub fn start_region(app: &AppHandle) {
    perform(app, Action::Region);
}

/// 최근 파일 목록이 바뀌었으므로 메뉴를 다시 만든다.
pub fn refresh_menu(app: &AppHandle) {
    let Some(tray) = app.tray_by_id("main") else {
        return;
    };
    let keys = match default_config_path().and_then(|p| Settings::load(&p)) {
        Ok(settings) => settings.hotkeys,
        // 설정을 읽지 못하면 메뉴를 그대로 둔다. 이유는 설정을 여는 곳에서 알린다.
        Err(e) => {
            eprintln!("{e}");
            return;
        }
    };
    let updated = build_menu(app, &keys).and_then(|menu| tray.set_menu(Some(menu)));
    if let Err(e) = updated {
        eprintln!("메뉴를 고치지 못했습니다: {e}");
    }
}

/// 캡처가 겹쳐 실행되지 않게 한다.
static CAPTURING: AtomicBool = AtomicBool::new(false);

fn perform(app: &AppHandle, action: Action) {
    if !action.available() {
        return;
    }
    if action == Action::Quit {
        app.exit(0);
        return;
    }
    if action == Action::Settings {
        settings_window::open(app);
        return;
    }
    if action == Action::Library {
        library_window::open(app);
        return;
    }
    // 스크롤 캡처 중에는 스크롤 키로 끝내고, 다른 캡처는 받지 않는다.
    if scroll_window::is_active(app) {
        if action == Action::Scroll {
            scroll_window::finish(app);
        }
        return;
    }
    // 영역 선택 화면이 열려 있으면 그 화면이 찍히지 않도록 무시한다.
    if select::is_open(app) || CAPTURING.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    // 화면 수집은 화면 조작 스레드를 막지 않도록 따로 실행한다.
    std::thread::spawn(move || {
        notify::close_toasts(&app);
        std::thread::sleep(SETTLE);
        if let Err(e) = capture(&app, action) {
            gui::report_error(&app, &format!("{e:#}"));
        }
        CAPTURING.store(false, Ordering::SeqCst);
    });
}

fn capture(app: &AppHandle, action: Action) -> anyhow::Result<()> {
    let options = ShotOptions::default();
    match action {
        Action::Region => select::open(app, options, StartMode::Region, false),
        Action::FixedSize => select::open(app, options, StartMode::Fixed, false),
        Action::FullScreen => {
            let capturer = system_capturer();
            match capturer.monitors()?.as_slice() {
                [only] => {
                    let settings = Settings::load(&default_config_path()?)?;
                    let frame = capturer.grab(&CaptureTarget::Monitor { id: only.id })?;
                    notify::deliver(app, frame, settings, options);
                    Ok(())
                }
                _ => select::open(app, options, StartMode::Full, false),
            }
        }
        Action::Scroll => select::open(app, options, StartMode::Region, true),
        _ => Ok(()),
    }
}

fn build_menu(app: &AppHandle, keys: &HotkeySettings) -> tauri::Result<Menu<tauri::Wry>> {
    let menu = Menu::new(app)?;
    for entry in MENU {
        let Some((action, id, text)) = entry else {
            menu.append(&PredefinedMenuItem::separator(app)?)?;
            continue;
        };
        let item = |accelerator: Option<&str>| {
            MenuItem::with_id(app, id, text, action.available(), accelerator)
        };
        // 단축키 표기가 잘못돼도 메뉴는 보여 준다. 잘못된 값은 등록할 때 알린다.
        let item = item(action.hotkey(keys)).or_else(|_| item(None))?;
        menu.append(&item)?;
        // 목록 항목 아래에 최근 파일을 보여 준다. 누르면 기본 프로그램으로 연다.
        if action == Action::Library {
            for name in library_window::recent_names(RECENT) {
                let id = format!("{RECENT_PREFIX}{name}");
                let text = format!("    {name}");
                menu.append(&MenuItem::with_id(app, id, text, true, None::<&str>)?)?;
            }
        }
    }
    Ok(menu)
}

/// 등록하지 못한 단축키. 설정 화면에서 보여 준다.
#[derive(Default)]
pub struct FailedHotkeys(Mutex<Vec<String>>);

/// 등록하지 못한 단축키 문자열 목록.
pub fn failed_hotkeys(app: &AppHandle) -> Vec<String> {
    app.try_state::<FailedHotkeys>()
        .map(|f| f.0.lock().unwrap_or_else(PoisonError::into_inner).clone())
        .unwrap_or_default()
}

/// 전역 단축키를 모두 푼다. 설정 화면에서 새 키를 입력받는 동안 쓴다.
pub fn pause_hotkeys(app: &AppHandle) {
    if let Err(e) = app.global_shortcut().unregister_all() {
        eprintln!("단축키를 해제하지 못했습니다: {e}");
    }
}

/// 전역 단축키를 다시 등록하고, 실패한 항목의 이름과 키를 돌려준다.
fn register_hotkeys(app: &AppHandle, keys: &HotkeySettings) -> Vec<String> {
    pause_hotkeys(app);
    let mut failed = Vec::new();
    let mut failed_keys = Vec::new();
    for (action, _, text) in MENU.into_iter().flatten() {
        if !action.available() || !action.is_global() {
            continue;
        }
        let Some(key) = action.hotkey(keys) else {
            continue;
        };
        let result = app
            .global_shortcut()
            .on_shortcut(key, move |app, _, event| {
                if event.state() == ShortcutState::Pressed {
                    perform(app, action);
                }
            });
        if let Err(e) = result {
            eprintln!("단축키 등록 실패({key}): {e}");
            failed.push(format!("{text}({key})"));
            failed_keys.push(key.to_owned());
        }
    }
    if let Some(state) = app.try_state::<FailedHotkeys>() {
        *state.0.lock().unwrap_or_else(PoisonError::into_inner) = failed_keys;
    }
    failed
}

/// 바뀐 단축키를 등록하고 메뉴의 단축키 표시를 고친다. 메뉴 막대 앱이 아니면 아무것도 하지 않는다.
pub fn reload(app: &AppHandle, keys: &HotkeySettings) {
    let Some(tray) = app.tray_by_id("main") else {
        return;
    };
    register_hotkeys(app, keys);
    let updated = build_menu(app, keys).and_then(|menu| tray.set_menu(Some(menu)));
    if let Err(e) = updated {
        eprintln!("메뉴를 고치지 못했습니다: {e}");
    }
}

/// 메뉴 막대 아이콘, 메뉴, 단축키를 준비한다.
pub fn setup(app: &mut App) -> anyhow::Result<()> {
    // Dock(화면 아래 앱 모음)에 아이콘을 두지 않는 메뉴 막대 앱으로 만든다.
    #[cfg(target_os = "macos")]
    app.set_activation_policy(tauri::ActivationPolicy::Accessory);

    let (settings, problem) = match default_config_path().and_then(|path| Settings::load(&path)) {
        Ok(settings) => (settings, None),
        // 설정 파일이 깨져도 앱은 켜서 이유를 알린다. 파일은 건드리지 않는다.
        Err(e) => (Settings::default(), Some(e.to_string())),
    };
    let icon = Image::from_bytes(include_bytes!("../icons/tray.png"))
        .context("메뉴 막대 아이콘을 읽지 못했습니다")?;
    TrayIconBuilder::with_id("main")
        .icon(icon)
        .icon_as_template(true)
        .tooltip("K캡처")
        .menu(&build_menu(app.handle(), &settings.hotkeys)?)
        .on_menu_event(|app, event| {
            if let Some(name) = event.id().0.strip_prefix(RECENT_PREFIX) {
                library_window::open_recent(app, name.to_owned());
                return;
            }
            let action = MENU
                .into_iter()
                .flatten()
                .find(|(_, id, _)| event.id() == id);
            if let Some((action, _, _)) = action {
                perform(app, action);
            }
        })
        .build(app)?;

    let handle = app.handle().clone();
    // 설정을 읽지 못했으면 안내를 띄우지 않는다. 저장할 수 없기 때문이다.
    match problem {
        Some(problem) => {
            notify::show_message(&handle, "설정을 읽지 못해 기본값을 씁니다", &problem);
        }
        None => onboarding::start(&handle, settings.onboarding),
    }
    let failed = register_hotkeys(&handle, &settings.hotkeys);
    if !failed.is_empty() {
        let message = format!(
            "다른 프로그램이 쓰고 있거나 잘못된 단축키입니다: {}. 메뉴 막대에서는 계속 쓸 수 있습니다.",
            failed.join(", ")
        );
        notify::show_message(&handle, "일부 단축키를 등록하지 못했습니다", &message);
    }
    println!("K캡처가 메뉴 막대에서 실행 중입니다");
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::str::FromStr;

    use tauri_plugin_global_shortcut::Shortcut;

    use super::*;

    #[test]
    fn default_hotkeys_are_valid_and_unique() {
        let keys = HotkeySettings::default();
        let parsed: Vec<Shortcut> = MENU
            .into_iter()
            .flatten()
            .filter(|(action, ..)| action.is_global())
            .map(|(action, ..)| Shortcut::from_str(action.hotkey(&keys).unwrap()).unwrap())
            .collect();
        assert_eq!(parsed.len(), 6);
        assert!(Action::Scroll.available());
        assert!(Action::Library.available() && Action::Library.is_global());
        assert!(Action::Settings.available() && !Action::Settings.is_global());
        for (i, a) in parsed.iter().enumerate() {
            assert!(parsed[i + 1..].iter().all(|b| b != a));
        }
    }

    #[test]
    fn unfinished_features_are_disabled() {
        assert!(!Action::Record.available());
    }
}
