//! 저장 완료 알림과 저장 실패·오류 안내 창.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use kcapture_capture::{thumbnail, to_bmp};
use kcapture_core::file_name::candidate_file_name;
use kcapture_core::settings::Settings;
use kcapture_core::{Frame, MonitorInfo, Rect};
use kcapture_record::{find_ffmpeg, recover};
use serde::Serialize;
use tauri::{AppHandle, Manager, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use tauri_plugin_dialog::DialogExt;

use crate::cli::ShotOptions;
use crate::gui::{Running, quit_if_once};
use crate::overlay_window::region_in_view;
use crate::shot::{Stored, store};

/// 저장 완료 알림이 떠 있는 시간.
const TOAST_TIME: Duration = Duration::from_secs(5);
const TOAST_SIZE: (f64, f64) = (380.0, 172.0);
/// 복사 알림 창의 이름 앞부분, 크기, 떠 있는 시간(copied.css의 움직임과 맞춘다).
const COPIED: &str = "copied-";
const COPIED_SIZE: (f64, f64) = (340.0, 90.0);
const COPIED_TIME: Duration = Duration::from_millis(1900);

/// 캡처한 곳. 화면 좌표의 가운데 점과, 그 점이 있는 모니터의 영역이다.
#[derive(Debug, Clone, Copy)]
pub struct Spot {
    center: (f64, f64),
    screen: (f64, f64, f64, f64),
}

impl Spot {
    /// `info` 모니터에서 캡처한 `rect`(물리 픽셀). `None`이면 모니터 전체다.
    pub fn of(info: &MonitorInfo, rect: Option<Rect>) -> Self {
        let (width, height) = info.logical_size();
        let (x, y) = info.origin;
        let center = rect.map_or((width / 2.0, height / 2.0), |rect| {
            let region = region_in_view(info, rect);
            (region.0 + region.2 / 2.0, region.1 + region.3 / 2.0)
        });
        Self {
            center: (x + center.0, y + center.1),
            screen: (x, y, width, height),
        }
    }

    /// `size` 창을 가운데에 놓을 왼쪽 위. 모니터 밖으로는 나가지 않는다.
    fn place(&self, size: (f64, f64)) -> (f64, f64) {
        let (x, y, w, h) = self.screen;
        let inside = |center: f64, length: f64, from: f64, screen: f64| {
            (center - length / 2.0)
                .min(from + screen - length)
                .max(from)
        };
        (
            inside(self.center.0, size.0, x, w),
            inside(self.center.1, size.1, y, h),
        )
    }
}

/// 캡처한 곳 가운데에 "클립보드에 복사했습니다"를 잠깐 보여 준다. 클릭은 아래로 넘어간다.
pub fn show_copied(app: &AppHandle, spot: Spot) {
    let label = format!("{COPIED}{}", next_label(&app.state::<Notices>(), "n"));
    let (x, y) = spot.place(COPIED_SIZE);
    let built = WebviewWindowBuilder::new(app, &label, WebviewUrl::App("copied.html".into()))
        .title("K캡처 복사 알림")
        .position(x, y)
        .inner_size(COPIED_SIZE.0, COPIED_SIZE.1)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(false)
        .build();
    let window = match built {
        Ok(window) => window,
        Err(e) => {
            eprintln!("복사 알림을 띄우지 못했습니다: {e}");
            return;
        }
    };
    if let Err(e) = window.set_ignore_cursor_events(true) {
        eprintln!("복사 알림이 클릭을 넘기지 못합니다: {e}");
    }
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(COPIED_TIME);
        destroy(&app, &label);
    });
}

/// 저장 완료 알림 하나.
struct Toast {
    stored: Stored,
    size: (u32, u32),
    thumbnail: Option<Frame>,
    /// 영상이면 길이.
    video: Option<Duration>,
    /// 스크롤 캡처의 결과다.
    scroll: bool,
}

/// 저장하지 못해 보관 중인 이미지.
#[derive(Clone)]
struct Unsaved {
    frame: Frame,
    settings: Settings,
    options: ShotOptions,
}

/// 저장하지 못해 임시 파일로 남은 녹화.
#[derive(Clone)]
pub struct UnsavedVideo {
    /// 녹화 내용이 남아 있는 임시 파일.
    pub temp: PathBuf,
    /// 저장하려던 파일.
    pub output: PathBuf,
    /// 저장한 뒤 완료 알림을 띄울지 여부.
    pub notify: bool,
}

/// 저장하지 못해 다시 시도할 수 있는 것.
#[derive(Clone)]
enum Failed {
    Image(Box<Unsaved>),
    Video(UnsavedVideo),
}

/// 안내 창 하나.
struct Notice {
    title: String,
    message: String,
    unsaved: Option<Failed>,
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

/// 이미지를 저장하고 결과를 알린다. 클립보드에 복사했으면 캡처한 곳(`spot`)에도 알린다.
/// 저장에 실패하면 저장 실패 안내를 띄운다.
pub fn deliver(
    app: &AppHandle,
    frame: Frame,
    settings: Settings,
    options: ShotOptions,
    spot: Option<Spot>,
) {
    let once = app.try_state::<Running>().is_some_and(|r| r.once);
    match store(&frame, &settings, &options) {
        Ok(stored) if once => app.exit(i32::from(stored.warning.is_some())),
        Ok(stored) => {
            crate::library_window::changed(app);
            if let Some(warning) = &stored.warning {
                show_message(app, "클립보드에 복사하지 못했습니다", warning);
            } else if settings.save.notify_after_save {
                if let Some(spot) = spot.filter(|_| stored.copied) {
                    show_copied(app, spot);
                }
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
            scroll: false,
        },
    );
}

/// 스크롤 캡처 저장 완료 알림을 띄운다.
pub fn announce_scroll(app: &AppHandle, stored: Stored, size: (u32, u32), picture: Option<Frame>) {
    open_toast(
        app,
        Toast {
            stored,
            size,
            thumbnail: picture,
            video: None,
            scroll: true,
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
            scroll: false,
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

/// 저장 완료 알림과 복사 알림을 모두 닫는다. 다음 캡처에 알림이 찍히지 않게 한다.
pub fn close_toasts(app: &AppHandle) {
    for label in app.webview_windows().into_keys() {
        if label.starts_with(COPIED) {
            destroy(app, &label);
        }
    }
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
    let height = match notice.unsaved {
        // 영상은 설명이 길다.
        Some(Failed::Video(_)) => 400.0,
        Some(Failed::Image(_)) => 330.0,
        None => 220.0,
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

/// 단추를 고르는 질문 창을 띄우고, 답이 오면 받을 곳을 돌려준다. 고른 단추의 번호이며
/// 물을 수 없었으면 `None`이다. 화면 조작 스레드에서 답을 기다리면 안 된다.
pub fn ask(
    app: &AppHandle,
    title: String,
    message: String,
    buttons: &'static [&'static str],
) -> Receiver<Option<usize>> {
    let (answer, wait) = channel();
    let asked = app.run_on_main_thread(move || {
        // 기다리는 쪽이 없어도 된다.
        let _ = answer.send(kcapture_platform::ask(&title, &message, buttons));
    });
    if let Err(e) = asked {
        // 보내는 쪽이 사라지므로 받는 쪽은 답이 없다고 안다.
        eprintln!("질문 창을 띄우지 못했습니다: {e}");
    }
    wait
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
        unsaved: Some(Failed::Image(Box::new(unsaved))),
    };
    std::thread::spawn(move || open_notice(&app_handle, notice));
}

/// 영상 저장 실패 안내를 띄운다. 임시 파일은 지우지 않는다.
pub fn show_video_failure(app: &AppHandle, reason: &str, video: UnsavedVideo) {
    eprintln!("{reason} (임시 파일: {})", video.temp.display());
    // 폴더 탓이면 변환 도구의 긴 오류 대신 알아볼 수 있는 이유를 보여 준다.
    let reason = if video.output.parent().is_some_and(|f| !writable(f)) {
        "저장 폴더에 쓸 수 없습니다. 권한이 없거나 폴더가 없어졌을 수 있습니다."
    } else {
        reason
    };
    let app_handle = app.clone();
    let notice = Notice {
        title: "영상 파일을 저장하지 못했습니다".to_owned(),
        message: format!(
            "임시 파일은 보관되어 있습니다. 다른 폴더를 고르면 그 위치로 옮겨 저장합니다.\n원인: {reason}"
        ),
        unsaved: Some(Failed::Video(video)),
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
    scroll: bool,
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
            scroll: t.scroll,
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
    /// `message`(확인만), `image`(스크린샷 저장 실패), `video`(영상 저장 실패).
    kind: &'static str,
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
            kind: match n.unsaved {
                None => "message",
                Some(Failed::Image(_)) => "image",
                Some(Failed::Video(_)) => "video",
            },
        })
        .ok_or_else(|| "안내 정보가 없습니다".to_owned())
}

fn unsaved_of(window: &WebviewWindow, notices: &Notices) -> Result<Failed, String> {
    lock(&notices.notices)
        .get(window.label())
        .and_then(|n| n.unsaved.clone())
        .ok_or_else(|| "보관 중인 내용이 없습니다".to_owned())
}

/// 폴더에 새 파일을 만들 수 있는지 여부. 확인에 쓴 파일은 지운다.
fn writable(folder: &Path) -> bool {
    let probe = folder.join(format!(".kcapture-쓰기확인-{}", std::process::id()));
    let made = std::fs::File::create_new(&probe).is_ok();
    if made {
        // 방금 만든 빈 파일이다.
        let _ = std::fs::remove_file(&probe);
    }
    made
}

/// `wanted`가 비어 있으면 그대로, 이미 있으면 다른 이름의 파일.
fn free_output(wanted: &Path) -> Option<PathBuf> {
    let folder = wanted.parent()?;
    let stem = wanted.file_stem()?.to_str()?;
    (1..10_000)
        .map(|number| folder.join(candidate_file_name(stem, number, "mp4")))
        .find(|path| !path.exists())
}

/// 임시 파일을 영상 파일로 옮겨 저장한다. 성공하면 안내 창을 닫는다.
fn save_video(app: &AppHandle, label: &str, video: &UnsavedVideo) -> Result<(), String> {
    let output = free_output(&video.output).ok_or("저장할 파일 이름을 정하지 못했습니다")?;
    let ffmpeg = find_ffmpeg().map_err(|e| e.to_string())?;
    recover(&ffmpeg, &video.temp, &output)
        .map_err(|e| format!("저장하지 못했습니다. 임시 파일은 그대로 있습니다.\n원인: {e}"))?;
    crate::library_window::changed(app);
    destroy(app, label);
    if video.notify {
        let duration = kcapture_core::mp4::duration(&output).unwrap_or_default();
        let stored = Stored {
            path: output,
            copied: false,
            warning: None,
        };
        announce_video(app, stored, duration);
    }
    Ok(())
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
    match unsaved_of(&window, &notices)? {
        Failed::Image(unsaved) => save_again(window.app_handle(), window.label(), *unsaved),
        Failed::Video(video) => save_video(window.app_handle(), window.label(), &video),
    }
}

/// 다른 폴더를 골라 이번 것만 그곳에 저장한다.
#[tauri::command(async)]
pub fn save_elsewhere(window: WebviewWindow, notices: State<'_, Notices>) -> Result<(), String> {
    let unsaved = unsaved_of(&window, &notices)?;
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
    let folder = folder.into_path().map_err(|e| e.to_string())?;
    match unsaved {
        Failed::Image(mut unsaved) => {
            unsaved.options.out = Some(folder);
            save_again(app, window.label(), *unsaved)
        }
        Failed::Video(mut video) => {
            let name = video.output.file_name().ok_or("파일 이름이 없습니다")?;
            video.output = folder.join(name);
            save_video(app, window.label(), &video)
        }
    }
}

/// 저장하지 못한 녹화의 임시 파일을 폴더에서 보여 준다.
#[tauri::command(async)]
pub fn reveal_unsaved(window: WebviewWindow, notices: State<'_, Notices>) -> Result<(), String> {
    match unsaved_of(&window, &notices)? {
        Failed::Video(video) => {
            kcapture_platform::reveal_file(&video.temp).map_err(|e| e.to_string())
        }
        Failed::Image(_) => Err("임시 파일이 없습니다".to_owned()),
    }
}

#[tauri::command(async)]
pub fn copy_failed(window: WebviewWindow, notices: State<'_, Notices>) -> Result<(), String> {
    match unsaved_of(&window, &notices)? {
        Failed::Image(unsaved) => {
            kcapture_platform::copy_image(&unsaved.frame).map_err(|e| e.to_string())
        }
        Failed::Video(_) => Err("영상은 클립보드에 복사하지 않습니다".to_owned()),
    }
}

#[tauri::command]
pub fn close_window(window: WebviewWindow) {
    let app = window.app_handle().clone();
    destroy(&app, window.label());
    quit_if_once(&app, 1);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copy_notice_sits_at_the_center_of_the_capture_and_stays_on_screen() {
        let info = MonitorInfo {
            id: kcapture_core::MonitorId(1),
            width: 3000,
            height: 2000,
            scale: 2.0,
            is_primary: true,
            is_builtin: true,
            origin: (100.0, 0.0),
        };
        let at = |rect| Spot::of(&info, rect).place((340.0, 90.0));
        // 전체 화면은 모니터 가운데, 영역은 영역 가운데다.
        assert_eq!(at(None), (680.0, 455.0));
        let rect = |x, y| {
            Some(Rect {
                x,
                y,
                w: 200,
                h: 100,
            })
        };
        assert_eq!(at(rect(1000, 600)), (480.0, 280.0));
        // 작은 영역이 모서리에 있어도 모니터 밖으로 나가지 않는다.
        assert_eq!(at(rect(0, 0)), (100.0, 0.0));
        assert_eq!(at(rect(2800, 1900)), (1260.0, 910.0));
    }

    #[test]
    fn keeps_the_wanted_name_unless_it_is_taken() {
        let folder = std::env::temp_dir().join(format!("kcapture-저장실패-{}", std::process::id()));
        assert!(std::fs::create_dir_all(&folder).is_ok());
        let wanted = folder.join("녹화.mp4");
        assert_eq!(free_output(&wanted), Some(wanted.clone()));
        assert!(std::fs::write(&wanted, "x").is_ok());
        let next = free_output(&wanted);
        assert!(next.is_some_and(|p| p != wanted && p.parent() == Some(folder.as_path())));
        assert!(writable(&folder));
        let _ = std::fs::remove_dir_all(&folder);
        assert!(!writable(&folder));
    }
}
