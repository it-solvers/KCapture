//! 영역 선택 화면(F2, F3). 정지 화면을 모니터마다 전체 화면 창에 깔고 그 위에서 고른다.

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use anyhow::Context;
use kcapture_capture::{ScreenCapturer, crop, system_capturer, to_bmp};
use kcapture_core::selection::{DragKind, Selector, Size, image_to_view, view_to_image};
use kcapture_core::settings::{Settings, SizePreset, default_config_path};
use kcapture_core::{CaptureTarget, Frame, MonitorInfo, Rect};
use serde::Serialize;
use tauri::http;
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

use crate::cli::ShotOptions;

/// 화면이 이 시간 안에 준비되지 않으면 실패로 알리고 끝낸다.
const READY_TIMEOUT: Duration = Duration::from_secs(10);

/// 모니터 한 대의 정지 화면과 선택 상태.
struct Screen {
    info: MonitorInfo,
    frame: Frame,
    selector: Selector,
}

impl Screen {
    fn new(info: MonitorInfo, frame: Frame) -> Self {
        let selector = Selector::new(Size {
            w: frame.width(),
            h: frame.height(),
        });
        Self {
            info,
            frame,
            selector,
        }
    }

    fn view(&self, view: (f64, f64), reduced: bool) -> View {
        let rect = self.selector.rect();
        let shown = rect.map(|r| image_to_view((r.w, r.h), view, self.selector.bounds()));
        View {
            rect: rect.map(RectView::from),
            shown,
            fixed: self.selector.is_fixed(),
            locked: self.selector.is_locked(),
            reduced,
        }
    }

    /// 선택한 부분만 잘라 낸 이미지.
    fn selected(&self) -> anyhow::Result<Frame> {
        let rect = self.selector.rect().context("먼저 영역을 고르세요")?;
        Ok(crop(&self.frame, rect)?)
    }
}

/// 창 이름(`selector-번호`)별 화면과 공통 값.
struct Shared {
    screens: Mutex<HashMap<String, Screen>>,
    settings: Mutex<Settings>,
    ready: Mutex<HashSet<String>>,
    options: ShotOptions,
    started: Instant,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn label(number: usize) -> String {
    format!("selector-{number}")
}

#[derive(Serialize)]
struct RectView {
    x: i32,
    y: i32,
    w: u32,
    h: u32,
}

impl From<Rect> for RectView {
    fn from(r: Rect) -> Self {
        Self {
            x: r.x,
            y: r.y,
            w: r.w,
            h: r.h,
        }
    }
}

/// 화면에 그릴 선택 상태.
#[derive(Serialize)]
struct View {
    rect: Option<RectView>,
    /// 선택 영역이 화면에서 보이는 크기.
    shown: Option<(f64, f64)>,
    fixed: bool,
    locked: bool,
    /// 고정 크기가 모니터보다 커서 줄였다.
    reduced: bool,
}

#[derive(Serialize)]
struct MonitorView {
    number: usize,
    width: u32,
    height: u32,
    scale: f64,
    builtin: bool,
}

#[derive(Serialize)]
struct Init {
    number: usize,
    monitors: Vec<MonitorView>,
    presets: Vec<(u32, u32)>,
}

fn presets(settings: &Settings) -> Vec<(u32, u32)> {
    settings
        .presets
        .iter()
        .map(|p| (p.width, p.height))
        .collect()
}

fn with_screen<T>(
    window: &WebviewWindow,
    shared: &Shared,
    action: impl FnOnce(&mut Screen) -> T,
) -> Result<T, String> {
    lock(&shared.screens)
        .get_mut(window.label())
        .map(action)
        .ok_or_else(|| "이 창의 화면 정보가 없습니다".to_owned())
}

#[tauri::command]
fn init(window: WebviewWindow, shared: State<'_, Shared>) -> Result<Init, String> {
    let screens = lock(&shared.screens);
    let mut monitors: Vec<MonitorView> = (1..=screens.len())
        .filter_map(|number| {
            screens.get(&label(number)).map(|s| MonitorView {
                number,
                width: s.info.width,
                height: s.info.height,
                scale: s.info.scale,
                builtin: s.info.is_builtin,
            })
        })
        .collect();
    monitors.sort_by_key(|m| m.number);
    let number = monitors
        .iter()
        .map(|m| m.number)
        .find(|&n| label(n) == window.label())
        .ok_or("이 창의 화면 정보가 없습니다")?;
    Ok(Init {
        number,
        monitors,
        presets: presets(&lock(&shared.settings)),
    })
}

/// 정지 화면이 그려졌으므로 창을 보여 준다.
#[tauri::command]
fn ready(window: WebviewWindow, shared: State<'_, Shared>) -> Result<(), String> {
    let show = || -> tauri::Result<()> {
        window.show()?;
        window.set_simple_fullscreen(true)?;
        if window.label() == label(1) {
            window.set_focus()?;
        }
        Ok(())
    };
    show().map_err(|e| e.to_string())?;
    lock(&shared.ready).insert(window.label().to_owned());
    println!(
        "영역 선택 화면 준비({}): {}ms",
        window.label(),
        shared.started.elapsed().as_millis()
    );
    Ok(())
}

#[tauri::command]
fn fail(app: AppHandle, message: String) {
    eprintln!("영역 선택 화면을 열지 못했습니다: {message}");
    app.exit(1);
}

#[tauri::command]
fn focus(window: WebviewWindow) -> Result<(), String> {
    window.set_focus().map_err(|e| e.to_string())
}

/// 마우스 동작. `phase`는 `start`, `drag`, `end`, `hover`, `click`이다.
#[tauri::command]
fn pointer(
    window: WebviewWindow,
    shared: State<'_, Shared>,
    phase: String,
    kind: Option<String>,
    point: (f64, f64),
    view: (f64, f64),
) -> Result<View, String> {
    // 한 모니터에서 고르기 시작하면 다른 모니터의 선택은 지운다.
    if phase == "start" || phase == "click" {
        for (name, other) in lock(&shared.screens).iter_mut() {
            if name != window.label() && other.selector.rect().is_some() {
                other.selector.clear();
                window
                    .emit_to(name.as_str(), "cleared", ())
                    .map_err(|e| e.to_string())?;
            }
        }
    }
    let kind = kind
        .map(|k| k.parse::<DragKind>())
        .transpose()?
        .unwrap_or(DragKind::New);
    with_screen(&window, &shared, |screen| {
        let at = view_to_image(point, view, screen.selector.bounds());
        let selector = &mut screen.selector;
        match phase.as_str() {
            "start" => selector.start_drag(kind, at),
            "drag" => selector.drag_to(at),
            "end" => {
                selector.drag_to(at);
                selector.end_drag();
            }
            "hover" => selector.hover(at),
            "click" => selector.click(at),
            _ => {}
        }
        screen.view(view, false)
    })
}

#[tauri::command]
fn nudge(
    window: WebviewWindow,
    shared: State<'_, Shared>,
    dx: i32,
    dy: i32,
    view: (f64, f64),
) -> Result<View, String> {
    with_screen(&window, &shared, |screen| {
        screen.selector.nudge(dx, dy);
        screen.view(view, false)
    })
}

/// 선택 방식을 바꾼다. `size`가 있으면 고정 크기, 없으면 영역 선택이다.
#[tauri::command]
fn set_mode(
    window: WebviewWindow,
    shared: State<'_, Shared>,
    size: Option<(u32, u32)>,
    view: (f64, f64),
) -> Result<View, String> {
    with_screen(&window, &shared, |screen| {
        let reduced = match size {
            Some((w, h)) => screen.selector.use_fixed(Size { w, h }),
            None => {
                screen.selector.use_region();
                false
            }
        };
        screen.view(view, reduced)
    })
}

/// 현재 크기를 프리셋으로 설정 파일에 저장한다.
#[tauri::command]
fn save_preset(
    shared: State<'_, Shared>,
    width: u32,
    height: u32,
) -> Result<Vec<(u32, u32)>, String> {
    let preset = SizePreset { width, height };
    let path = default_config_path().map_err(|e| e.to_string())?;
    // 파일을 다시 읽어 다른 항목의 최신 값을 지킨다.
    let mut latest = Settings::load(&path).map_err(|e| e.to_string())?;
    if !latest.presets.contains(&preset) {
        latest.presets.push(preset);
        latest.save(&path).map_err(|e| e.to_string())?;
    }
    let list = presets(&latest);
    *lock(&shared.settings) = latest;
    Ok(list)
}

/// 저장하고 끝낸다. 저장에 실패하면 화면을 닫지 않고 이유를 돌려준다.
fn finish(app: &AppHandle, shared: &Shared, frame: &Frame) -> Result<(), String> {
    let settings = lock(&shared.settings).clone();
    let warning =
        crate::shot::store(frame, &settings, &shared.options).map_err(|e| format!("{e:#}"))?;
    app.exit(i32::from(warning.is_some()));
    Ok(())
}

#[tauri::command(async)]
fn confirm(app: AppHandle, window: WebviewWindow, shared: State<'_, Shared>) -> Result<(), String> {
    let frame = with_screen(&window, &shared, |s| s.selected())?.map_err(|e| format!("{e:#}"))?;
    finish(&app, &shared, &frame)
}

/// 번호에 해당하는 모니터의 정지 화면 전체를 저장한다.
#[tauri::command(async)]
fn capture_monitor(app: AppHandle, shared: State<'_, Shared>, number: usize) -> Result<(), String> {
    let frame = lock(&shared.screens)
        .get(&label(number))
        .map(|s| s.frame.clone())
        .ok_or("없는 모니터 번호입니다")?;
    finish(&app, &shared, &frame)
}

#[tauri::command]
fn cancel(app: AppHandle) {
    println!("취소했습니다");
    app.exit(0);
}

/// `frame://localhost/창이름` 요청에 정지 화면을 돌려준다.
fn frame_response(app: &AppHandle, requester: &str, path: &str) -> http::Response<Vec<u8>> {
    let name = path.trim_start_matches('/');
    let bmp = (name == requester)
        .then(|| app.try_state::<Shared>())
        .flatten()
        .and_then(|shared| lock(&shared.screens).get(name).map(|s| to_bmp(&s.frame)));
    let (status, body) = match bmp {
        Some(Ok(body)) => (http::StatusCode::OK, body),
        _ => (http::StatusCode::NOT_FOUND, Vec::new()),
    };
    let mut response = http::Response::new(body);
    *response.status_mut() = status;
    response.headers_mut().insert(
        http::header::CONTENT_TYPE,
        http::HeaderValue::from_static("image/bmp"),
    );
    response
}

fn open_window(app: &AppHandle, number: usize, info: &MonitorInfo) -> tauri::Result<()> {
    let (width, height) = info.logical_size();
    WebviewWindowBuilder::new(app, label(number), WebviewUrl::App("index.html".into()))
        .title("K캡처 영역 선택")
        .position(info.origin.0, info.origin.1)
        .inner_size(width, height)
        .decorations(false)
        .shadow(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .accept_first_mouse(true)
        .visible(false)
        .build()?;
    Ok(())
}

/// 모든 모니터를 먼저 찍은 뒤 영역 선택 화면을 연다. 저장하거나 취소하면 프로그램이 끝난다.
pub fn run(options: ShotOptions) -> anyhow::Result<()> {
    let started = Instant::now();
    let settings = Settings::load(&default_config_path()?)?;
    let capturer = system_capturer();
    let mut screens = HashMap::new();
    let mut windows = Vec::new();
    for (number, info) in (1..).zip(capturer.monitors()?) {
        let frame = capturer.grab(&CaptureTarget::Monitor { id: info.id })?;
        screens.insert(label(number), Screen::new(info, frame));
        windows.push((number, info));
    }
    anyhow::ensure!(!windows.is_empty(), "연결된 모니터가 없습니다");
    let expected = windows.len();
    let shared = Shared {
        screens: Mutex::new(screens),
        settings: Mutex::new(settings),
        ready: Mutex::new(HashSet::new()),
        options,
        started,
    };

    tauri::Builder::default()
        .manage(shared)
        .register_uri_scheme_protocol("frame", |context, request| {
            frame_response(
                context.app_handle(),
                context.webview_label(),
                request.uri().path(),
            )
        })
        .invoke_handler(tauri::generate_handler![
            init,
            ready,
            fail,
            focus,
            pointer,
            nudge,
            set_mode,
            save_preset,
            confirm,
            capture_monitor,
            cancel
        ])
        .setup(move |app| {
            for (number, info) in &windows {
                open_window(app.handle(), *number, info)?;
            }
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                std::thread::sleep(READY_TIMEOUT);
                let ready = handle
                    .try_state::<Shared>()
                    .map_or(0, |s| lock(&s.ready).len());
                if ready < expected {
                    eprintln!("영역 선택 화면이 준비되지 않아 종료합니다. 다시 실행하세요.");
                    handle.exit(1);
                }
            });
            Ok(())
        })
        .run(tauri::generate_context!())
        .context("영역 선택 화면을 실행하지 못했습니다")
}

#[cfg(test)]
mod tests {
    use kcapture_capture::fake::FakeCapturer;

    use super::*;

    #[test]
    fn selection_on_screen_matches_saved_pixel_size() {
        let capturer = FakeCapturer::new(&[(600, 400)]);
        let info = capturer.monitors().unwrap()[0];
        let frame = capturer
            .grab(&CaptureTarget::Monitor { id: info.id })
            .unwrap();
        let mut screen = Screen::new(info, frame);
        // 화면 좌표 300×200(배율 2)에서 드래그한다.
        let view = (300.0, 200.0);
        let at = |p| view_to_image(p, view, screen.selector.bounds());
        let (from, to) = (at((10.0, 20.0)), at((110.5, 70.0)));
        screen.selector.start_drag(DragKind::New, from);
        screen.selector.drag_to(to);

        let selected = screen.selected().unwrap();
        assert_eq!((selected.width(), selected.height()), (201, 100));
        assert_eq!(screen.view(view, false).shown, Some((100.5, 50.0)));
    }

    #[test]
    fn nothing_selected_is_explained() {
        let capturer = FakeCapturer::new(&[(2, 2)]);
        let info = capturer.monitors().unwrap()[0];
        let frame = capturer
            .grab(&CaptureTarget::Monitor { id: info.id })
            .unwrap();
        assert!(Screen::new(info, frame).selected().is_err());
    }
}
