//! 저장 완료 알림과 저장 실패·오류 안내 창.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use kcapture_capture::{thumbnail, to_bmp};
use kcapture_core::Frame;
use kcapture_core::settings::Settings;
use serde::Serialize;
use tauri::{AppHandle, Manager, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use tauri_plugin_dialog::DialogExt;

use crate::cli::ShotOptions;
use crate::gui::{Running, quit_if_once};
use crate::shot::{Stored, store};

/// 저장 완료 알림이 떠 있는 시간.
const TOAST_TIME: Duration = Duration::from_secs(5);
const TOAST_SIZE: (f64, f64) = (380.0, 172.0);

/// 저장 완료 알림 하나.
struct Toast {
    stored: Stored,
    size: (u32, u32),
    thumbnail: Option<Frame>,
    /// 영상이면 길이.
    video: Option<Duration>,
}

/// 저장하지 못해 보관 중인 이미지.
#[derive(Clone)]
struct Unsaved {
    frame: Frame,
    settings: Settings,
    options: ShotOptions,
}

/// 안내 창 하나.
struct Notice {
    title: String,
    message: String,
    unsaved: Option<Unsaved>,
}

/// 열려 있는 알림과 안내 창의 내용.
#[derive(Default)]
pub struct Notices {
    toasts: Mutex<HashMap<String, Toast>>,
    notices: Mutex<HashMap<String, Notice>>,
    count: AtomicU32,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn next_label(notices: &Notices, kind: &str) -> String {
    format!("{kind}-{}", notices.count.fetch_add(1, Ordering::Relaxed))
}

/// 이미지를 저장하고 결과를 알린다. 저장에 실패하면 저장 실패 안내를 띄운다.
pub fn deliver(app: &AppHandle, frame: Frame, settings: Settings, options: ShotOptions) {
    let once = app.try_state::<Running>().is_some_and(|r| r.once);
    match store(&frame, &settings, &options) {
        Ok(stored) if once => app.exit(i32::from(stored.warning.is_some())),
        Ok(stored) => {
            crate::library_window::changed(app);
            if let Some(warning) = &stored.warning {
                show_message(app, "클립보드에 복사하지 못했습니다", warning);
            } else if settings.save.notify_after_save {
                show_toast(app, stored, &frame);
            }
        }
        Err(e) => show_save_failure(
            app,
            format!("{e:#}"),
            Unsaved {
                frame,
                settings,
                options,
            },
        ),
    }
}

fn show_toast(app: &AppHandle, stored: Stored, frame: &Frame) {
    let size = (frame.width(), frame.height());
    announce(app, stored, size, thumbnail(frame, (144, 96)).ok());
}

/// 저장 완료 알림을 띄운다. 큰 이미지는 작은 그림 없이 띄울 수 있다.
pub fn announce(app: &AppHandle, stored: Stored, size: (u32, u32), picture: Option<Frame>) {
    open_toast(
        app,
        Toast {
            stored,
            size,
            thumbnail: picture,
            video: None,
        },
    );
}

/// 영상 저장 완료 알림을 띄운다.
pub fn announce_video(app: &AppHandle, stored: Stored, duration: Duration) {
    open_toast(
        app,
        Toast {
            stored,
            size: (0, 0),
            thumbnail: None,
            video: Some(duration),
        },
    );
}

fn open_toast(app: &AppHandle, toast: Toast) {
    close_toasts(app);
    let notices = app.state::<Notices>();
    let label = next_label(&notices, "toast");
    lock(&notices.toasts).insert(label.clone(), toast);
    // 주 모니터의 오른쪽 위에 띄운다.
    let x = app.primary_monitor().ok().flatten().map_or(0.0, |m| {
        let width = f64::from(m.size().width) / m.scale_factor();
        width - TOAST_SIZE.0 - 12.0
    });
    let built = WebviewWindowBuilder::new(app, &label, WebviewUrl::App("toast.html".into()))
        .title("K캡처 알림")
        .position(x.max(0.0), 40.0)
        .inner_size(TOAST_SIZE.0, TOAST_SIZE.1)
        .decorations(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .accept_first_mouse(true)
        .focused(false)
        .build();
    if let Err(e) = built {
        eprintln!("저장 알림을 띄우지 못했습니다: {e}");
        lock(&notices.toasts).remove(&label);
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(TOAST_TIME);
        destroy(&app, &label);
    });
}

fn destroy(app: &AppHandle, label: &str) {
    if let Some(notices) = app.try_state::<Notices>() {
        lock(&notices.toasts).remove(label);
        lock(&notices.notices).remove(label);
    }
    if let Some(window) = app.get_webview_window(label) {
        // 이미 닫히는 중이면 실패해도 된다.
        let _ = window.destroy();
    }
}

/// 저장 완료 알림을 모두 닫는다. 다음 캡처에 알림이 찍히지 않게 한다.
pub fn close_toasts(app: &AppHandle) {
    let labels: Vec<String> = lock(&app.state::<Notices>().toasts)
        .keys()
        .cloned()
        .collect();
    for label in labels {
        destroy(app, &label);
    }
}

fn open_notice(app: &AppHandle, notice: Notice) {
    let notices = app.state::<Notices>();
    let label = next_label(&notices, "notice");
    let height = if notice.unsaved.is_some() {
        330.0
    } else {
        220.0
    };
    lock(&notices.notices).insert(label.clone(), notice);
    let built = WebviewWindowBuilder::new(app, &label, WebviewUrl::App("notice.html".into()))
        .title("K캡처")
        .inner_size(360.0, height)
        .center()
        .resizable(false)
        .always_on_top(true)
        .focused(true)
        .build();
    match built {
        Ok(window) => {
            let _ = window.set_focus();
        }
        Err(e) => eprintln!("안내 창을 띄우지 못했습니다: {e}"),
    }
}

/// 확인 단추만 있는 안내 창을 띄운다.
pub fn show_message(app: &AppHandle, title: &str, message: &str) {
    let app_handle = app.clone();
    let notice = Notice {
        title: title.to_owned(),
        message: message.to_owned(),
        unsaved: None,
    };
    // 창은 화면 조작 스레드를 막지 않는 곳에서 만든다.
    std::thread::spawn(move || open_notice(&app_handle, notice));
}

fn show_save_failure(app: &AppHandle, message: String, unsaved: Unsaved) {
    eprintln!("{message}");
    let app_handle = app.clone();
    let notice = Notice {
        title: "저장하지 못했습니다".to_owned(),
        message,
        unsaved: Some(unsaved),
    };
    std::thread::spawn(move || open_notice(&app_handle, notice));
}

/// 알림 창에 그릴 작은 그림의 BMP 데이터.
pub fn thumbnail_bmp_of(app: &AppHandle, label: &str) -> Option<Vec<u8>> {
    let notices = app.try_state::<Notices>()?;
    let toasts = lock(&notices.toasts);
    to_bmp(toasts.get(label)?.thumbnail.as_ref()?).ok()
}

#[derive(Serialize)]
pub struct ToastInfo {
    file_name: String,
    width: u32,
    height: u32,
    copied: bool,
    /// 영상이면 길이(초).
    video_seconds: Option<u64>,
}

#[tauri::command]
pub fn toast_info(window: WebviewWindow, notices: State<'_, Notices>) -> Result<ToastInfo, String> {
    lock(&notices.toasts)
        .get(window.label())
        .map(|t| ToastInfo {
            file_name: t
                .stored
                .path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            width: t.size.0,
            height: t.size.1,
            copied: t.stored.copied,
            video_seconds: t.video.map(|d| d.as_secs()),
        })
        .ok_or_else(|| "알림 정보가 없습니다".to_owned())
}

/// 알림의 파일에 `action`을 하고 알림을 닫는다. 경로는 화면에서 받지 않고 보관한 값을 쓴다.
fn use_toast_file(
    window: &WebviewWindow,
    action: fn(&std::path::Path) -> Result<(), kcapture_platform::OpenError>,
) {
    let app = window.app_handle();
    let path = lock(&app.state::<Notices>().toasts)
        .get(window.label())
        .map(|t| t.stored.path.clone());
    if let Some(path) = path
        && let Err(e) = action(&path)
    {
        show_message(app, "파일을 열지 못했습니다", &e.to_string());
    }
    destroy(app, window.label());
}

#[tauri::command(async)]
pub fn toast_open(window: WebviewWindow) {
    use_toast_file(&window, kcapture_platform::open_file);
}

#[tauri::command(async)]
pub fn toast_reveal(window: WebviewWindow) {
    use_toast_file(&window, kcapture_platform::reveal_file);
}

#[derive(Serialize)]
pub struct NoticeInfo {
    title: String,
    message: String,
    save_failed: bool,
}

#[tauri::command]
pub fn notice_info(
    window: WebviewWindow,
    notices: State<'_, Notices>,
) -> Result<NoticeInfo, String> {
    lock(&notices.notices)
        .get(window.label())
        .map(|n| NoticeInfo {
            title: n.title.clone(),
            message: n.message.clone(),
            save_failed: n.unsaved.is_some(),
        })
        .ok_or_else(|| "안내 정보가 없습니다".to_owned())
}

fn unsaved_of(window: &WebviewWindow, notices: &Notices) -> Result<Unsaved, String> {
    lock(&notices.notices)
        .get(window.label())
        .and_then(|n| n.unsaved.clone())
        .ok_or_else(|| "보관 중인 이미지가 없습니다".to_owned())
}

/// 보관한 이미지를 다시 저장한다. 성공하면 안내 창을 닫는다.
fn save_again(app: &AppHandle, label: &str, unsaved: Unsaved) -> Result<(), String> {
    let stored =
        store(&unsaved.frame, &unsaved.settings, &unsaved.options).map_err(|e| format!("{e:#}"))?;
    crate::library_window::changed(app);
    destroy(app, label);
    if let Some(warning) = &stored.warning {
        show_message(app, "클립보드에 복사하지 못했습니다", warning);
    } else if unsaved.settings.save.notify_after_save {
        show_toast(app, stored, &unsaved.frame);
    }
    Ok(())
}

#[tauri::command(async)]
pub fn retry_save(window: WebviewWindow, notices: State<'_, Notices>) -> Result<(), String> {
    let unsaved = unsaved_of(&window, &notices)?;
    save_again(window.app_handle(), window.label(), unsaved)
}

/// 다른 폴더를 골라 이번 이미지만 그곳에 저장한다.
#[tauri::command(async)]
pub fn save_elsewhere(window: WebviewWindow, notices: State<'_, Notices>) -> Result<(), String> {
    let mut unsaved = unsaved_of(&window, &notices)?;
    let app = window.app_handle();
    let Some(folder) = app
        .dialog()
        .file()
        .set_title("저장할 폴더")
        .set_parent(&window)
        .blocking_pick_folder()
    else {
        return Ok(());
    };
    unsaved.options.out = Some(folder.into_path().map_err(|e| e.to_string())?);
    save_again(app, window.label(), unsaved)
}

#[tauri::command(async)]
pub fn copy_failed(window: WebviewWindow, notices: State<'_, Notices>) -> Result<(), String> {
    let unsaved = unsaved_of(&window, &notices)?;
    kcapture_platform::copy_image(&unsaved.frame).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn close_window(window: WebviewWindow) {
    let app = window.app_handle().clone();
    destroy(&app, window.label());
    quit_if_once(&app, 1);
}
