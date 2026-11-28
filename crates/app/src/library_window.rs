//! 캡처 목록 화면(F12). 화면은 파일 이름만 보내고, 경로는 저장 폴더 안에서만 만든다.

use std::path::PathBuf;

use chrono::{DateTime, Datelike, Local, Timelike};
use kcapture_capture::{image_size, load_image};
use kcapture_core::file_name::CaptureKind;
use kcapture_core::library::{self, Entry};
use kcapture_core::mp4;
use kcapture_core::settings::{Settings, default_config_path, default_save_dir};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

use crate::{gui, notify, tray};

/// 캡처 목록 창 이름.
pub const LABEL: &str = "library";

/// 목록 창을 연다. 이미 열려 있으면 앞으로 가져온다.
pub fn open(app: &AppHandle) {
    let app = app.clone();
    // 창은 화면 조작 스레드를 막지 않는 곳에서 만든다.
    std::thread::spawn(move || {
        if let Some(window) = app.get_webview_window(LABEL) {
            let _ = window.show().and_then(|()| window.set_focus());
            return;
        }
        let built = WebviewWindowBuilder::new(&app, LABEL, WebviewUrl::App("library.html".into()))
            .title("K캡처 캡처 목록")
            .inner_size(1100.0, 720.0)
            .min_inner_size(720.0, 420.0)
            .center()
            .build();
        match built {
            Ok(window) => {
                let _ = window.set_focus();
            }
            Err(e) => gui::report_error(&app, &format!("캡처 목록을 열지 못했습니다: {e}")),
        }
    });
}

/// 저장 폴더의 파일이 바뀌었다. 열린 목록과 메뉴의 최근 파일을 새로 읽게 한다.
pub fn changed(app: &AppHandle) {
    if app.get_webview_window(LABEL).is_some()
        && let Err(e) = app.emit_to(LABEL, "library-changed", ())
    {
        eprintln!("캡처 목록에 알리지 못했습니다: {e}");
    }
    tray::refresh_menu(app);
}

fn folder() -> Result<PathBuf, String> {
    let settings = default_config_path()
        .and_then(|path| Settings::load(&path))
        .map_err(|e| e.to_string())?;
    match settings.save.folder {
        Some(folder) => Ok(folder),
        None => default_save_dir().map_err(|e| e.to_string()),
    }
}

fn file(name: &str) -> Result<PathBuf, String> {
    library::file_path(&folder()?, name).map_err(|e| e.to_string())
}

/// 최근 파일 이름. 읽지 못하면 비어 있다(목록 화면에서 이유를 알린다).
pub fn recent_names(count: usize) -> Vec<String> {
    folder()
        .ok()
        .and_then(|f| library::scan(&f).ok())
        .map(|entries| entries.into_iter().take(count).map(|e| e.name).collect())
        .unwrap_or_default()
}

/// 메뉴의 최근 파일을 기본 프로그램으로 연다.
pub fn open_recent(app: &AppHandle, name: String) {
    let app = app.clone();
    std::thread::spawn(move || {
        let result = file(&name)
            .and_then(|path| kcapture_platform::open_file(&path).map_err(|e| e.to_string()));
        if let Err(message) = result {
            notify::show_message(&app, "파일을 열지 못했습니다", &message);
            tray::refresh_menu(&app);
        }
    });
}

/// 목록의 한 줄.
#[derive(Serialize)]
pub struct Item {
    name: String,
    /// `shot`, `scroll`, `video`.
    kind: &'static str,
    size: u64,
    dimensions: Option<(u32, u32)>,
    /// 영상 길이(초).
    seconds: Option<u64>,
    /// `2026-11-28` 형식의 날짜.
    date: String,
    /// `08:30` 형식의 시각.
    time: String,
}

/// 목록 화면에 그릴 값.
#[derive(Serialize)]
pub struct Library {
    folder: String,
    today: String,
    yesterday: String,
    capture_key: String,
    items: Vec<Item>,
}

fn date_of(time: DateTime<Local>) -> String {
    format!("{:04}-{:02}-{:02}", time.year(), time.month(), time.day())
}

fn item(folder: &std::path::Path, entry: Entry) -> Item {
    let time = DateTime::<Local>::from(entry.modified);
    let (kind, dimensions) = match entry.kind {
        CaptureKind::Screenshot => ("shot", image_size(&folder.join(&entry.name)).ok()),
        CaptureKind::Scroll => ("scroll", image_size(&folder.join(&entry.name)).ok()),
        CaptureKind::Recording => ("video", None),
    };
    let seconds = (entry.kind == CaptureKind::Recording)
        .then(|| mp4::duration(&folder.join(&entry.name)))
        .flatten()
        .map(|d| d.as_secs());
    Item {
        name: entry.name,
        kind,
        size: entry.size,
        dimensions,
        seconds,
        date: date_of(time),
        time: format!("{:02}:{:02}", time.hour(), time.minute()),
    }
}

/// 저장 폴더를 읽어 목록을 돌려준다.
#[tauri::command(async)]
pub fn library_list() -> Result<Library, String> {
    let folder = folder()?;
    let items = library::scan(&folder)
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|entry| item(&folder, entry))
        .collect();
    let settings = default_config_path()
        .and_then(|path| Settings::load(&path))
        .map_err(|e| e.to_string())?;
    let now = Local::now();
    Ok(Library {
        folder: folder.display().to_string(),
        today: date_of(now),
        yesterday: now
            .checked_sub_days(chrono::Days::new(1))
            .map(date_of)
            .unwrap_or_default(),
        capture_key: kcapture_platform::shortcut_label(&settings.hotkeys.region_capture),
        items,
    })
}

/// 컴퓨터의 기본 프로그램으로 연다.
#[tauri::command(async)]
pub fn library_open(name: String) -> Result<(), String> {
    kcapture_platform::open_file(&file(&name)?).map_err(|e| e.to_string())
}

/// 파일이 선택된 상태로 폴더를 연다.
#[tauri::command(async)]
pub fn library_reveal(name: String) -> Result<(), String> {
    kcapture_platform::reveal_file(&file(&name)?).map_err(|e| e.to_string())
}

/// 이미지를 클립보드에 복사한다.
#[tauri::command(async)]
pub fn library_copy(name: String) -> Result<(), String> {
    let frame = load_image(&file(&name)?).map_err(|e| e.to_string())?;
    kcapture_platform::copy_image(&frame).map_err(|e| e.to_string())
}

/// 파일 이름을 바꾼다.
#[tauri::command(async)]
pub fn library_rename(window: WebviewWindow, name: String, new_name: String) -> Result<(), String> {
    library::rename(&folder()?, &name, &new_name).map_err(|e| e.to_string())?;
    tray::refresh_menu(window.app_handle());
    Ok(())
}

/// 파일들을 휴지통으로 옮긴다. 일부가 실패하면 나머지는 옮기고 실패 이유를 돌려준다.
#[tauri::command(async)]
pub fn library_trash(window: WebviewWindow, names: Vec<String>) -> Result<(), String> {
    let folder = folder()?;
    let failures: Vec<String> = names
        .iter()
        .filter_map(|name| {
            library::file_path(&folder, name)
                .map_err(|e| e.to_string())
                .and_then(|path| kcapture_platform::move_to_trash(&path).map_err(|e| e.to_string()))
                .err()
        })
        .collect();
    tray::refresh_menu(window.app_handle());
    match failures.first() {
        None => Ok(()),
        Some(first) => Err(format!("{}개를 옮기지 못했습니다. {first}", failures.len())),
    }
}

/// 목록 창을 닫고 영역 선택 캡처를 시작한다. 목록 창이 찍히지 않게 먼저 닫는다.
#[tauri::command]
pub fn library_capture(window: WebviewWindow) -> Result<(), String> {
    let app = window.app_handle().clone();
    window.destroy().map_err(|e| e.to_string())?;
    tray::start_region(&app);
    Ok(())
}

/// 목록 창을 닫고 녹화할 영역을 고른다.
#[tauri::command]
pub fn library_record(window: WebviewWindow) -> Result<(), String> {
    let app = window.app_handle().clone();
    window.destroy().map_err(|e| e.to_string())?;
    tray::start_record(&app);
    Ok(())
}
