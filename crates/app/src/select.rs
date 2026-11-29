//! 영역 선택 화면(F2, F3). 정지 화면을 모니터마다 전체 화면 창에 깔고 그 위에서 고른다.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use anyhow::Context;
use kcapture_capture::{ScreenCapturer, crop, system_capturer, to_bmp};
use kcapture_core::selection::{DragKind, Selector, Size, image_to_view, view_to_image};
use kcapture_core::settings::{Settings, SettingsError, SizePreset, default_config_path};
use kcapture_core::{CaptureTarget, Frame, MonitorInfo, Rect};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

use crate::cli::ShotOptions;
use crate::{record_window, scroll_window};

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

/// 처음에 고를 방식.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum StartMode {
    /// 영역 선택.
    Region,
    /// 고정 크기.
    Fixed,
    /// 전체 화면(모니터 선택).
    Full,
}

/// 고른 영역으로 할 일.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Purpose {
    /// 스크린샷.
    Shot,
    /// 스크롤 캡처.
    Scroll,
    /// 영상 녹화.
    Record,
}

/// 한 번의 영역 선택. 창 이름별 화면과 공통 값을 담는다.
pub struct Session {
    screens: HashMap<String, Screen>,
    settings: Settings,
    options: ShotOptions,
    mode: StartMode,
    purpose: Purpose,
    ready: HashSet<String>,
    started: Instant,
}

/// 열려 있는 영역 선택. 없으면 `None`.
#[derive(Default)]
pub struct Selecting {
    session: Mutex<Option<Session>>,
    /// 창 이름이 겹치지 않도록 세는 번호.
    count: AtomicU32,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn with_session<T>(
    selecting: &Selecting,
    action: impl FnOnce(&mut Session) -> T,
) -> Result<T, String> {
    lock(&selecting.session)
        .as_mut()
        .map(action)
        .ok_or_else(|| "영역 선택이 이미 끝났습니다".to_owned())
}

/// 창 이름 끝의 모니터 번호.
fn number_of(label: &str) -> Option<usize> {
    label.rsplit('-').next()?.parse().ok()
}

#[derive(Serialize)]
pub struct RectView {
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
pub struct View {
    rect: Option<RectView>,
    /// 선택 영역이 화면에서 보이는 크기.
    shown: Option<(f64, f64)>,
    fixed: bool,
    locked: bool,
    /// 고정 크기가 모니터보다 커서 줄였다.
    reduced: bool,
}

#[derive(Serialize)]
pub struct MonitorView {
    number: usize,
    width: u32,
    height: u32,
    scale: f64,
    builtin: bool,
}

#[derive(Serialize)]
pub struct Init {
    mode: StartMode,
    number: usize,
    monitors: Vec<MonitorView>,
    presets: Vec<(u32, u32)>,
    fixed_size: (u32, u32),
    /// 고른 영역으로 할 일.
    purpose: Purpose,
}

pub fn presets(settings: &Settings) -> Vec<(u32, u32)> {
    settings
        .presets
        .iter()
        .map(|p| (p.width, p.height))
        .collect()
}

fn with_screen<T>(
    window: &WebviewWindow,
    selecting: &Selecting,
    action: impl FnOnce(&mut Screen) -> T,
) -> Result<T, String> {
    with_session(selecting, |s| s.screens.get_mut(window.label()).map(action))?
        .ok_or_else(|| "이 창의 화면 정보가 없습니다".to_owned())
}

#[tauri::command]
pub fn init(window: WebviewWindow, selecting: State<'_, Selecting>) -> Result<Init, String> {
    with_session(&selecting, |session| {
        let mut monitors: Vec<MonitorView> = session
            .screens
            .iter()
            .filter_map(|(name, s)| {
                Some(MonitorView {
                    number: number_of(name)?,
                    width: s.info.width,
                    height: s.info.height,
                    scale: s.info.scale,
                    builtin: s.info.is_builtin,
                })
            })
            .collect();
        monitors.sort_by_key(|m| m.number);
        let number = number_of(window.label())
            .filter(|_| session.screens.contains_key(window.label()))
            .ok_or("이 창의 화면 정보가 없습니다")?;
        Ok(Init {
            purpose: session.purpose,
            mode: session.mode,
            number,
            monitors,
            presets: presets(&session.settings),
            fixed_size: (
                session.settings.fixed_size.width,
                session.settings.fixed_size.height,
            ),
        })
    })?
}

/// 정지 화면이 그려졌으므로 창을 보여 준다.
#[tauri::command]
pub fn ready(window: WebviewWindow, selecting: State<'_, Selecting>) -> Result<(), String> {
    let show = || -> tauri::Result<()> {
        window.show()?;
        window.set_simple_fullscreen(true)?;
        if number_of(window.label()) == Some(1) {
            take_keys(&window)?;
        }
        Ok(())
    };
    show().map_err(|e| e.to_string())?;
    with_session(&selecting, |session| {
        session.ready.insert(window.label().to_owned());
        println!(
            "영역 선택 화면 준비({}): {}ms",
            window.label(),
            session.started.elapsed().as_millis()
        );
    })
}

#[tauri::command]
pub fn fail(app: AppHandle, message: String) {
    let message = format!("영역 선택 화면을 열지 못했습니다: {message}");
    end(&app);
    crate::gui::report_error(&app, &message);
}

#[tauri::command]
pub fn focus(window: WebviewWindow) -> Result<(), String> {
    take_keys(&window).map_err(|e| e.to_string())
}

/// 창과 그 안의 웹 화면이 키 입력을 받게 한다. 창만 앞으로 가져오면 웹 화면은 한 번 누르기
/// 전까지 Esc·Space를 받지 못한다.
fn take_keys(window: &WebviewWindow) -> tauri::Result<()> {
    window.set_focus()?;
    let webview: &tauri::Webview = window.as_ref();
    webview.set_focus()
}

/// 마우스 동작. `phase`는 `start`, `drag`, `end`, `hover`, `click`이다.
#[tauri::command]
pub fn pointer(
    window: WebviewWindow,
    selecting: State<'_, Selecting>,
    phase: String,
    kind: Option<String>,
    point: (f64, f64),
    view: (f64, f64),
) -> Result<View, String> {
    // 한 모니터에서 고르기 시작하면 다른 모니터의 선택은 지운다.
    if phase == "start" || phase == "click" {
        let cleared = with_session(&selecting, |session| {
            let mut cleared = Vec::new();
            for (name, other) in &mut session.screens {
                if name != window.label() && other.selector.rect().is_some() {
                    other.selector.clear();
                    cleared.push(name.clone());
                }
            }
            cleared
        })?;
        for name in cleared {
            window
                .emit_to(name.as_str(), "cleared", ())
                .map_err(|e| e.to_string())?;
        }
    }
    let kind = kind
        .map(|k| k.parse::<DragKind>())
        .transpose()?
        .unwrap_or(DragKind::New);
    let result = with_screen(&window, &selecting, |screen| {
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
        let resized = (phase == "end").then(|| selector.fixed_size()).flatten();
        (screen.view(view, false), resized)
    })?;
    let (shown, resized) = result;
    if let Some(size) = resized {
        remember_size(&selecting, size)?;
    }
    Ok(shown)
}

/// 고정 크기를 바꾸면 기억해 둔다. 선택 화면을 닫을 때 설정 파일에 저장한다.
fn remember_size(selecting: &Selecting, size: Size) -> Result<(), String> {
    with_session(selecting, |session| {
        session.settings.fixed_size = SizePreset {
            width: size.w,
            height: size.h,
        };
    })
}

#[tauri::command]
pub fn nudge(
    window: WebviewWindow,
    selecting: State<'_, Selecting>,
    dx: i32,
    dy: i32,
    view: (f64, f64),
) -> Result<View, String> {
    with_screen(&window, &selecting, |screen| {
        screen.selector.nudge(dx, dy);
        screen.view(view, false)
    })
}

/// 선택 방식을 바꾼다. `size`가 있으면 고정 크기, 없으면 영역 선택이다.
#[tauri::command]
pub fn set_mode(
    window: WebviewWindow,
    selecting: State<'_, Selecting>,
    size: Option<(u32, u32)>,
    view: (f64, f64),
) -> Result<View, String> {
    let (shown, applied) = with_screen(&window, &selecting, |screen| {
        let reduced = match size {
            Some((w, h)) => screen.selector.use_fixed(Size { w, h }),
            None => {
                screen.selector.use_region();
                false
            }
        };
        // 이 모니터에 맞춰 줄인 크기는 기억하지 않는다.
        let applied = screen.selector.fixed_size().filter(|_| !reduced);
        (screen.view(view, reduced), applied)
    })?;
    if let Some(size) = applied {
        remember_size(&selecting, size)?;
    }
    Ok(shown)
}

/// 현재 크기를 프리셋으로 설정 파일에 저장한다.
#[tauri::command]
pub fn save_preset(
    selecting: State<'_, Selecting>,
    width: u32,
    height: u32,
) -> Result<Vec<(u32, u32)>, String> {
    let latest = add_preset(width, height)?;
    let list = presets(&latest);
    with_session(&selecting, |s| {
        let current = s.settings.fixed_size;
        s.settings = latest;
        s.settings.fixed_size = current;
    })?;
    Ok(list)
}

/// 크기를 프리셋으로 설정 파일에 더하고, 저장한 설정을 돌려준다.
pub fn add_preset(width: u32, height: u32) -> Result<Settings, String> {
    let preset = SizePreset { width, height };
    let path = default_config_path().map_err(|e| e.to_string())?;
    // 파일을 다시 읽어 다른 항목의 최신 값을 지킨다.
    let mut latest = Settings::load(&path).map_err(|e| e.to_string())?;
    if !latest.presets.contains(&preset) {
        latest.presets.push(preset);
        latest.save(&path).map_err(|e| e.to_string())?;
    }
    Ok(latest)
}

/// 선택 화면을 닫고 상태를 비운다.
fn end(app: &AppHandle) -> Option<Session> {
    let session = take(app)?;
    close_windows(app, session.screens.keys());
    Some(session)
}

/// 선택 창들을 없앤다.
pub fn close_windows(app: &AppHandle, labels: impl IntoIterator<Item = impl AsRef<str>>) {
    for label in labels {
        if let Some(window) = app.get_webview_window(label.as_ref()) {
            // 이미 닫히는 중이면 실패해도 된다.
            let _ = window.destroy();
        }
    }
}

/// 창은 그대로 두고 상태만 비운다.
fn take(app: &AppHandle) -> Option<Session> {
    let session = lock(&app.state::<Selecting>().session).take()?;
    if let Err(e) = save_fixed_size(session.settings.fixed_size) {
        eprintln!("고정 크기를 저장하지 못했습니다: {e}");
        crate::notify::show_message(app, "고정 크기를 저장하지 못했습니다", &e.to_string());
    }
    Some(session)
}

/// 마지막 고정 크기만 설정 파일에 반영한다. 달라지지 않았으면 파일을 건드리지 않는다.
fn save_fixed_size(size: SizePreset) -> Result<(), SettingsError> {
    let path = default_config_path()?;
    let mut latest = Settings::load(&path)?;
    if latest.fixed_size == size {
        return Ok(());
    }
    latest.fixed_size = size;
    latest.save(&path)
}

/// 고른 이미지를 저장하고 선택을 끝낸다. 저장에 실패하면 저장 실패 안내를 띄운다.
fn finish(app: &AppHandle, frame: Frame, monitor: MonitorInfo) -> Result<(), String> {
    let session = end(app).ok_or("영역 선택이 이미 끝났습니다")?;
    crate::notify::deliver(app, frame, session.settings, session.options, Some(monitor));
    Ok(())
}

#[tauri::command(async)]
pub fn confirm(
    app: AppHandle,
    window: WebviewWindow,
    selecting: State<'_, Selecting>,
) -> Result<(), String> {
    match with_session(&selecting, |s| s.purpose)? {
        Purpose::Shot => {}
        Purpose::Scroll => return confirm_scroll(app, window, selecting),
        Purpose::Record => return confirm_record(app, window, selecting),
    }
    let (frame, monitor) = with_screen(&window, &selecting, |s| (s.selected(), s.info))?;
    finish(&app, frame.map_err(|e| format!("{e:#}"))?, monitor)
}

/// 고른 영역으로 스크롤 캡처를 시작한다.
fn confirm_scroll(
    app: AppHandle,
    window: WebviewWindow,
    selecting: State<'_, Selecting>,
) -> Result<(), String> {
    let chosen = hand_over(&app, &window, &selecting)?;
    scroll_window::start(
        &app,
        chosen.info,
        chosen.rect,
        chosen.options,
        chosen.windows,
    );
    Ok(())
}

/// 고른 영역으로 영상 녹화를 시작한다.
#[tauri::command]
pub fn confirm_record(
    app: AppHandle,
    window: WebviewWindow,
    selecting: State<'_, Selecting>,
) -> Result<(), String> {
    let chosen = hand_over(&app, &window, &selecting)?;
    record_window::start(&app, chosen.info, chosen.rect, chosen.windows);
    Ok(())
}

/// 다른 화면에 넘기는 선택 결과.
struct Chosen {
    info: MonitorInfo,
    rect: Rect,
    options: ShotOptions,
    /// 아직 열려 있는 선택 창.
    windows: Vec<String>,
}

/// 선택을 끝내되 창은 남긴다. 받는 쪽이 자기 화면을 그린 뒤에 닫아야 끊겨 보이지 않는다.
fn hand_over(
    app: &AppHandle,
    window: &WebviewWindow,
    selecting: &Selecting,
) -> Result<Chosen, String> {
    let (info, rect) = with_screen(window, selecting, |s| {
        s.selector.rect().map(|rect| (s.info, rect))
    })?
    .ok_or("먼저 영역을 고르세요")?;
    let session = take(app).ok_or("영역 선택이 이미 끝났습니다")?;
    Ok(Chosen {
        info,
        rect,
        options: session.options,
        windows: session.screens.keys().cloned().collect(),
    })
}

/// 번호에 해당하는 모니터의 정지 화면 전체를 저장한다.
#[tauri::command(async)]
pub fn capture_monitor(
    app: AppHandle,
    selecting: State<'_, Selecting>,
    number: usize,
) -> Result<(), String> {
    let (frame, monitor) = with_session(&selecting, |session| {
        session
            .screens
            .iter()
            .find(|(name, _)| number_of(name) == Some(number))
            .map(|(_, s)| (s.frame.clone(), s.info))
    })?
    .ok_or("없는 모니터 번호입니다")?;
    finish(&app, frame, monitor)
}

#[tauri::command]
pub fn cancel(app: AppHandle) {
    end(&app);
    println!("취소했습니다");
    crate::gui::quit_if_once(&app, 0);
}

/// 영역 선택 창에 깔 정지 화면의 BMP 데이터.
pub fn bmp_of(app: &AppHandle, label: &str) -> Option<Vec<u8>> {
    let selecting = app.try_state::<Selecting>()?;
    let session = lock(&selecting.session);
    to_bmp(&session.as_ref()?.screens.get(label)?.frame).ok()
}

/// 영역 선택 화면이 열려 있는지 여부.
pub fn is_open(app: &AppHandle) -> bool {
    lock(&app.state::<Selecting>().session).is_some()
}

fn open_window(app: &AppHandle, label: &str, info: &MonitorInfo) -> tauri::Result<()> {
    let (width, height) = info.logical_size();
    let window = WebviewWindowBuilder::new(app, label, WebviewUrl::App("index.html".into()))
        .title("K캡처 영역 선택")
        .position(info.origin.0, info.origin.1)
        .inner_size(width, height)
        .decorations(false)
        // 불투명한 창이 덮으면 아래 프로그램이 그리기를 멈춰, 닫을 때 영상 부분이 잠깐 검게 보인다.
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .accept_first_mouse(true)
        .visible(false)
        .build()?;
    crate::overlay_window::pin(&window, info, (0.0, 0.0), (width, height))?;
    Ok(())
}

/// 모든 모니터를 먼저 찍은 뒤 영역 선택 화면을 연다. 이미 열려 있으면 아무것도 하지 않는다.
///
/// 화면 조작 스레드가 아닌 곳에서 부른다.
pub fn open(
    app: &AppHandle,
    options: ShotOptions,
    mode: StartMode,
    purpose: Purpose,
) -> anyhow::Result<()> {
    let selecting = app.state::<Selecting>();
    if lock(&selecting.session).is_some() {
        return Ok(());
    }
    let started = Instant::now();
    let settings = Settings::load(&default_config_path()?)?;
    let capturer = system_capturer();
    let id = selecting.count.fetch_add(1, Ordering::Relaxed);
    let mut screens = HashMap::new();
    let mut windows = Vec::new();
    for (number, info) in (1..).zip(capturer.monitors()?) {
        let frame = capturer.grab(&CaptureTarget::Monitor { id: info.id })?;
        let label = format!("selector-{id}-{number}");
        screens.insert(label.clone(), Screen::new(info, frame));
        windows.push((label, info));
    }
    anyhow::ensure!(!windows.is_empty(), "연결된 모니터가 없습니다");
    let expected = windows.len();
    {
        let mut current = lock(&selecting.session);
        if current.is_some() {
            return Ok(());
        }
        *current = Some(Session {
            screens,
            settings,
            options,
            mode,
            purpose,
            ready: HashSet::new(),
            started,
        });
    }
    for (label, info) in &windows {
        if let Err(e) = open_window(app, label, info) {
            end(app);
            return Err(e).context("영역 선택 창을 만들지 못했습니다");
        }
    }
    let handle = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(READY_TIMEOUT);
        let stuck = lock(&handle.state::<Selecting>().session)
            .as_ref()
            .is_some_and(|s| {
                s.ready.len() < expected && s.screens.keys().any(|k| k == &windows[0].0)
            });
        if stuck {
            end(&handle);
            crate::gui::report_error(
                &handle,
                "영역 선택 화면이 준비되지 않았습니다. 다시 시도하세요.",
            );
        }
    });
    Ok(())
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
    fn window_label_ends_with_monitor_number() {
        assert_eq!(number_of("selector-3-2"), Some(2));
        assert_eq!(number_of("selector"), None);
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
