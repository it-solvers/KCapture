//! 설정 화면(F11). 항목을 바꾸면 바로 파일에 저장한다.

use std::str::FromStr;

use kcapture_core::file_name::{CaptureKind, candidate_file_name, file_stem};
use kcapture_core::settings::{
    HotkeySettings, ImageFormat, SettingChange, Settings, default_config_path, default_save_dir,
};
use kcapture_platform::{Permission, is_granted, open_permission_settings};
use serde::Serialize;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_global_shortcut::{Modifiers, Shortcut};

use crate::{gui, shot, tray};

/// 설정 창 이름.
pub const LABEL: &str = "settings";

/// 설정 창을 연다. 이미 열려 있으면 앞으로 가져온다.
pub fn open(app: &AppHandle) {
    let app = app.clone();
    // 창은 화면 조작 스레드를 막지 않는 곳에서 만든다.
    std::thread::spawn(move || {
        if let Some(window) = app.get_webview_window(LABEL) {
            let _ = window.show().and_then(|()| window.set_focus());
            return;
        }
        let (width, height) = crate::overlay_window::fit_screen(&app, 880.0, 720.0);
        let built = WebviewWindowBuilder::new(&app, LABEL, WebviewUrl::App("settings.html".into()))
            .title("K캡처 설정")
            .inner_size(width, height)
            .min_inner_size(720.0, 480.0)
            .center()
            .build();
        match built {
            Ok(window) => {
                let _ = window.set_focus();
            }
            Err(e) => gui::report_error(&app, &format!("설정 창을 열지 못했습니다: {e}")),
        }
    });
}

/// 설정 창이 닫힌다. 키를 입력받던 중이었을 수 있으므로 단축키를 다시 등록한다.
pub fn closed(app: &AppHandle) {
    match load() {
        Ok(settings) => tray::reload(app, &settings.hotkeys),
        Err(e) => eprintln!("{e}"),
    }
}

/// 설정 파일을 읽는다.
pub fn load() -> Result<Settings, String> {
    default_config_path()
        .and_then(|path| Settings::load(&path))
        .map_err(|e| e.to_string())
}

/// 설정을 다시 읽어 `change`만 반영해 저장한다. 다른 곳에서 바꾼 값을 덮어쓰지 않는다.
pub fn store(change: SettingChange) -> Result<Settings, String> {
    let path = default_config_path().map_err(|e| e.to_string())?;
    let mut settings = Settings::load(&path).map_err(|e| e.to_string())?;
    settings.apply(change).map_err(|e| e.to_string())?;
    settings.save(&path).map_err(|e| e.to_string())?;
    Ok(settings)
}

/// 단축키 한 줄.
#[derive(Serialize)]
pub struct HotkeyView {
    target: &'static str,
    name: &'static str,
    label: String,
    warning: Option<&'static str>,
}

/// 설정 화면에 그릴 값.
#[derive(Serialize)]
pub struct SettingsView {
    settings: Settings,
    folder: String,
    preview: String,
    hotkeys: Vec<HotkeyView>,
    version: &'static str,
    /// 마이크를 녹음할 수 있는 운영체제 판인지 여부.
    microphone_supported: bool,
    /// 마이크 권한을 허용했는지 여부.
    microphone_allowed: bool,
}

fn hotkey_rows(keys: &HotkeySettings) -> [(&'static str, &'static str, &str); 7] {
    [
        ("region_capture", "영역 선택 캡처", &keys.region_capture),
        (
            "full_screen_capture",
            "전체 화면 캡처",
            &keys.full_screen_capture,
        ),
        (
            "fixed_size_capture",
            "고정 크기 캡처",
            &keys.fixed_size_capture,
        ),
        (
            "scroll_capture",
            "스크롤 캡처 시작·끝내기",
            &keys.scroll_capture,
        ),
        ("record", "영상 녹화 시작·정지", &keys.record),
        ("pause_record", "녹화 일시정지·계속", &keys.pause_record),
        ("open_library", "캡처 목록 열기", &keys.open_library),
    ]
}

/// 단축키마다 보여 줄 경고를 정한다.
fn hotkey_views(keys: &HotkeySettings, failed: &[String]) -> Vec<HotkeyView> {
    let rows = hotkey_rows(keys);
    let parsed: Vec<Option<Shortcut>> = rows
        .iter()
        .map(|(.., key)| Shortcut::from_str(key).ok())
        .collect();
    rows.iter()
        .enumerate()
        .map(|(i, &(target, name, key))| {
            let duplicated = parsed[i].is_some()
                && parsed
                    .iter()
                    .enumerate()
                    .any(|(j, other)| j != i && *other == parsed[i]);
            let warning = if parsed[i].is_none() {
                Some("쓸 수 없는 키입니다. 다른 키를 고르세요.")
            } else if kcapture_platform::is_system_capture_shortcut(key) {
                Some("macOS 기본 화면 캡처와 겹칩니다. 다른 키를 고르세요.")
            } else if duplicated {
                Some("다른 기능과 같은 키입니다. 다른 키를 고르세요.")
            } else if failed.iter().any(|f| f == key) {
                Some("다른 프로그램이 쓰고 있어 등록하지 못했습니다. 다른 키를 고르세요.")
            } else {
                None
            };
            HotkeyView {
                target,
                name,
                label: kcapture_platform::shortcut_label(key),
                warning,
            }
        })
        .collect()
}

/// 지금 쓰는 저장 폴더의 표시 문자열.
pub fn save_folder(settings: &Settings) -> Result<String, String> {
    let folder = match &settings.save.folder {
        Some(folder) => folder.clone(),
        None => default_save_dir().map_err(|e| e.to_string())?,
    };
    Ok(folder.display().to_string())
}

fn view(app: &AppHandle, settings: Settings) -> Result<SettingsView, String> {
    let folder = save_folder(&settings)?;
    let extension = match settings.save.image_format {
        ImageFormat::Png => "png",
        ImageFormat::Jpeg => "jpg",
    };
    let stem = file_stem(
        &settings.save.file_name_pattern,
        CaptureKind::Screenshot,
        shot::now(),
    );
    Ok(SettingsView {
        folder,
        preview: candidate_file_name(&stem, 1, extension),
        hotkeys: hotkey_views(&settings.hotkeys, &tray::failed_hotkeys(app)),
        version: env!("CARGO_PKG_VERSION"),
        microphone_supported: kcapture_audio::microphone_supported(),
        microphone_allowed: is_granted(Permission::Microphone),
        settings,
    })
}

/// 지금 설정을 읽는다.
#[tauri::command]
pub fn settings_view(app: AppHandle) -> Result<SettingsView, String> {
    view(&app, load()?)
}

/// 단축키는 Control, Option(Alt), Command 중 하나를 포함해야 한다. 그렇지 않으면 글자 입력을 가로챈다.
fn check_shortcut(shortcut: &str) -> Result<(), String> {
    let parsed = Shortcut::from_str(shortcut).map_err(|_| "쓸 수 없는 키입니다".to_owned())?;
    if parsed
        .mods
        .intersects(Modifiers::CONTROL | Modifiers::ALT | Modifiers::SUPER)
    {
        Ok(())
    } else {
        Err(format!(
            "{} 중 하나를 함께 누르세요",
            kcapture_platform::MODIFIER_NAMES
        ))
    }
}

/// 항목 하나를 바꿔 저장한다.
#[tauri::command]
pub fn settings_change(app: AppHandle, change: SettingChange) -> Result<SettingsView, String> {
    let is_hotkey = match &change {
        SettingChange::Hotkey { shortcut, .. } => {
            check_shortcut(shortcut)?;
            true
        }
        _ => false,
    };
    let asks_microphone = matches!(change, SettingChange::Microphone(true));
    let settings = store(change)?;
    // 마이크를 켤 때 권한을 받는다. 처음이면 허용 안내를, 거부한 적이 있으면 시스템 설정을 연다.
    if asks_microphone && !is_granted(Permission::Microphone) {
        open_permission_settings(Permission::Microphone).map_err(|e| e.to_string())?;
    }
    if is_hotkey {
        tray::reload(&app, &settings.hotkeys);
    }
    view(&app, settings)
}

/// 새 키를 입력받기 시작(`true`)하거나 끝낸다. 입력받는 동안에는 전역 단축키를 푼다.
#[tauri::command]
pub fn settings_capture_key(app: AppHandle, active: bool) -> Result<SettingsView, String> {
    let settings = load()?;
    if active {
        tray::pause_hotkeys(&app);
    } else {
        tray::reload(&app, &settings.hotkeys);
    }
    view(&app, settings)
}

/// 앱에 함께 넣은 프로그램의 고지와 라이선스 파일을 폴더에서 보여 준다.
#[tauri::command(async)]
pub fn settings_licenses() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    // 맥은 앱 묶음의 Resources에, 윈도우는 설치 폴더에 있다.
    let places = ["../Resources/licenses/NOTICE.txt", "licenses/NOTICE.txt"];
    let notice = exe
        .parent()
        .and_then(|folder| {
            places
                .map(|place| folder.join(place))
                .into_iter()
                .find(|p| p.is_file())
        })
        .ok_or("함께 넣은 파일이 없습니다. 설치한 K캡처로 실행했는지 확인하세요")?;
    kcapture_platform::reveal_file(&notice).map_err(|e| e.to_string())
}

/// 폴더를 골라 저장 폴더로 정한다. 취소하면 그대로 둔다.
#[tauri::command(async)]
pub fn settings_pick_folder(window: WebviewWindow) -> Result<SettingsView, String> {
    let app = window.app_handle();
    let picked = app
        .dialog()
        .file()
        .set_title("저장 폴더")
        .set_parent(&window)
        .blocking_pick_folder();
    let settings = match picked {
        Some(folder) => store(SettingChange::Folder(
            folder.into_path().map_err(|e| e.to_string())?,
        ))?,
        None => load()?,
    };
    view(app, settings)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warns_about_duplicates_system_keys_and_failures() {
        let mut keys = HotkeySettings::default();
        keys.record = keys.region_capture.clone();
        keys.open_library = "Super+Shift+4".to_owned();
        let failed = [keys.full_screen_capture.clone()];
        let views = hotkey_views(&keys, &failed);
        assert!(views[0].warning.unwrap().contains("같은 키"));
        assert!(views[4].warning.unwrap().contains("같은 키"));
        assert!(views[1].warning.unwrap().contains("등록하지 못했"));
        assert!(views[2].warning.is_none());
        if cfg!(target_os = "macos") {
            assert!(views[6].warning.unwrap().contains("macOS"));
        }
    }

    #[test]
    fn shortcut_needs_a_real_modifier() {
        assert!(check_shortcut("Alt+Shift+1").is_ok());
        assert!(check_shortcut("Control+K").is_ok());
        assert!(check_shortcut("Shift+A").is_err());
        assert!(check_shortcut("A").is_err());
        assert!(check_shortcut("Alt+Nothing").is_err());
    }
}
