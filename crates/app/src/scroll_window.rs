//! 스크롤 캡처 화면(F6): 고른 영역의 테두리와, 영역 오른쪽 아래의 작은 조작 단추.
//!
//! "다음 쪽"을 누르면 K캡처가 정해진 만큼 대신 스크롤한 뒤 이어 붙인다. 결과가 들쭉날쭉해지지
//! 않도록, 사용자가 직접 스크롤한 화면은 붙이지 않는다.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use std::{io::BufWriter, thread};

use anyhow::Context;
use kcapture_capture::{ScreenCapturer, load_image, system_capturer, thumbnail};
use kcapture_core::selection::{Size, image_to_view};
use kcapture_core::settings::{Settings, default_config_path};
use kcapture_core::{CaptureTarget, MonitorInfo, Rect};
use kcapture_platform::{Permission, is_granted};
use kcapture_scroll::{Control, End, Options, Outcome, Shot, Status, run};
use serde::{Deserialize, Serialize};
use tauri::{
    AppHandle, Emitter, LogicalPosition, Manager, State, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder,
};

use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

use crate::cli::ShotOptions;
use crate::scroll_session::{SavedImage, TempRows, save_stitched};
use crate::shot::Stored;
use crate::{gui, library_window, notify, select};

const BORDER: &str = "scroll-border";
const BAR: &str = "scroll-bar";
/// 조작 단추 창의 크기(화면 좌표). 위쪽은 안내가 있을 때만 보인다.
const BAR_SIZE: (f64, f64) = (320.0, 72.0);
/// 영역 가장자리와 단추 사이.
const GAP: f64 = 8.0;
/// "다음 쪽"에서 영역 높이 중 내려가는 비율. 나머지는 겹친다.
const PAGE_RATIO: f64 = 0.6;
/// 한 번에 보내는 스크롤 양(화면 좌표)과 간격. 크게 한 번에 보내면 일부 프로그램이 건너뛴다.
const SCROLL_STEP: i32 = 60;
const SCROLL_INTERVAL: Duration = Duration::from_millis(30);
/// 스크롤을 보낸 뒤 이 시간 동안 새 행이 없으면 화면이 멈춘 것으로 본다.
const SETTLED: Duration = Duration::from_millis(500);
/// 캡처 영역 표시가 그려지기를 기다리는 최대 시간.
const DRAW_WAIT: Duration = Duration::from_millis(1500);
/// 선택 화면이 사라질 때까지 기다리는 시간.
const CLOSE_WAIT: Duration = Duration::from_millis(300);
/// 클립보드와 알림의 작은 그림을 만드는 최대 크기(바이트).
const IN_MEMORY_LIMIT: u64 = 300 * 1024 * 1024;

/// 캡처하는 동안 어느 창에 있어도 받는 키. 완료는 실수로 끝나지 않도록 키로 하지 않는다.
const KEYS: [(&str, ScrollCommand); 4] = [
    ("Space", ScrollCommand::Next),
    ("Enter", ScrollCommand::Next),
    ("NumpadEnter", ScrollCommand::Next),
    ("Escape", ScrollCommand::Cancel),
];

/// 막대에서 보내는 요청.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScrollCommand {
    /// 한 쪽 내려가기. 권한이 없으면 권한 설정을 연다.
    Next,
    /// 지금까지의 결과를 저장하고 끝내기.
    Finish,
    /// 최대 높이를 넘어 계속하고, 저장할 때 나누기.
    Split,
    /// 버리기.
    Cancel,
    /// 손쉬운 사용 권한 설정 열기.
    Permission,
}

/// 막대에 보여 줄 안내.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Notice {
    #[default]
    None,
    /// 겹치는 부분을 찾지 못했다.
    Lost,
    /// 더 내려갈 곳이 없다.
    End,
    /// 최대 높이에 닿았다.
    Full,
    /// 스크롤 입력을 보내지 못했다.
    Input,
}

/// 막대에 그릴 상태.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
pub struct Progress {
    height: u32,
    max_height: u32,
    /// "다음 쪽"을 처리하는 중이다.
    busy: bool,
    /// 대신 스크롤할 권한이 있다.
    can_scroll: bool,
    notice: Notice,
    saving: bool,
}

/// 테두리와 막대를 그릴 값. 좌표는 모니터 왼쪽 위 기준의 화면 좌표다.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct ScrollView {
    region: (f64, f64, f64, f64),
    progress: Progress,
}

struct Active {
    commands: Sender<ScrollCommand>,
    view: ScrollView,
    /// 캡처 영역 표시가 그려졌음을 알리는 곳.
    drawn: Sender<()>,
}

/// 진행 중인 스크롤 캡처. 없으면 `None`.
#[derive(Default)]
pub struct Scrolling(Mutex<Option<Active>>);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// 스크롤 캡처 중인지 여부.
pub fn is_active(app: &AppHandle) -> bool {
    lock(&app.state::<Scrolling>().0).is_some()
}

fn send(app: &AppHandle, command: ScrollCommand) {
    if let Some(active) = lock(&app.state::<Scrolling>().0).as_ref() {
        // 이미 끝나는 중이면 받는 쪽이 없어도 된다.
        let _ = active.commands.send(command);
    }
}

/// 단축키로 끝낸다.
pub fn finish(app: &AppHandle) {
    send(app, ScrollCommand::Finish);
}

/// 영역의 화면 좌표(모니터 기준). 픽셀과 화면 좌표의 변환은 core의 함수를 쓴다.
fn region_in_view(info: &MonitorInfo, rect: Rect) -> (f64, f64, f64, f64) {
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

/// 단추를 놓을 위치. 영역 안 오른쪽 아래에 둔다. 영역이 작아 대신 스크롤할 가운데를 가리면
/// 영역 바깥 오른쪽 아래에, 자리가 없으면 위에 둔다.
fn bar_position(region: (f64, f64, f64, f64), screen: (f64, f64)) -> (f64, f64) {
    let (x, y, w, h) = region;
    let (bar_w, bar_h) = BAR_SIZE;
    let left = (x + w - GAP - bar_w).clamp(0.0, (screen.0 - bar_w).max(0.0));
    let inside = y + h - GAP - bar_h;
    // 가운데 아래로 단추 창이 들어갈 자리가 있어야 안쪽에 둔다.
    let top = if h / 2.0 >= bar_h + GAP * 2.0 {
        inside
    } else if y + h + GAP + bar_h <= screen.1 {
        y + h + GAP
    } else if y - GAP - bar_h >= 0.0 {
        y - GAP - bar_h
    } else {
        inside
    };
    (left, top.max(0.0))
}

/// 영역 위에 테두리와 막대를 띄우고 스크롤 캡처를 시작한다.
///
/// `selectors`는 테두리가 그려진 뒤(실패해도 한 번은) 닫을 선택 창이다.
pub fn start(
    app: &AppHandle,
    info: MonitorInfo,
    rect: Rect,
    options: ShotOptions,
    selectors: Vec<String>,
) {
    let (commands, receiver) = channel();
    let view = ScrollView {
        region: region_in_view(&info, rect),
        progress: Progress {
            height: rect.h,
            can_scroll: is_granted(Permission::Accessibility),
            ..Progress::default()
        },
    };
    let (drawn, wait_drawn) = channel();
    {
        let state = app.state::<Scrolling>();
        let mut active = lock(&state.0);
        if active.is_some() {
            drop(active);
            select::close_windows(app, &selectors);
            return;
        }
        *active = Some(Active {
            commands,
            view,
            drawn,
        });
    }
    let app = app.clone();
    // 화면 수집과 창 만들기는 화면 조작 스레드를 막지 않는 곳에서 한다.
    thread::spawn(move || {
        // 선택 창을 닫는 중에 새 창을 만들면 새 창이 함께 사라지므로, 먼저 만들고 닫는다.
        // 새 창은 안 보이게 그린 뒤 선택 창과 한 번에 맞바꿔 깜박이지 않게 한다.
        let opened = open_windows(&app, &info, view.region);
        if opened.is_ok() && wait_drawn.recv_timeout(DRAW_WAIT).is_err() {
            eprintln!("캡처 영역 표시가 늦어 선택 화면을 먼저 닫습니다");
        }
        if opened.is_ok() {
            swap(&app, selectors.clone());
        }
        select::close_windows(&app, &selectors);
        let result = opened.and_then(|()| {
            thread::sleep(CLOSE_WAIT);
            register_keys(&app);
            record(&app, &info, rect, &options, view, &receiver)
        });
        close(&app);
        match result {
            Ok(()) => gui::quit_if_once(&app, 0),
            Err(e) => gui::report_error(&app, &format!("{e:#}")),
        }
    });
}

fn open_windows(
    app: &AppHandle,
    info: &MonitorInfo,
    region: (f64, f64, f64, f64),
) -> anyhow::Result<()> {
    let screen = info.logical_size();
    let border =
        WebviewWindowBuilder::new(app, BORDER, WebviewUrl::App("scroll-border.html".into()))
            .title("K캡처 캡처 영역")
            .position(info.origin.0, info.origin.1)
            .inner_size(screen.0, screen.1)
            .decorations(false)
            .transparent(true)
            .shadow(false)
            .resizable(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .focused(false)
            .build()
            .context("캡처 영역 표시를 만들지 못했습니다")?;
    // 테두리 창은 클릭과 스크롤을 아래 창으로 넘긴다.
    border.set_ignore_cursor_events(true)?;
    let (left, top) = bar_position(region, screen);
    let bar_at = LogicalPosition::new(info.origin.0 + left, info.origin.1 + top);
    let bar = WebviewWindowBuilder::new(app, BAR, WebviewUrl::App("scroll-bar.html".into()))
        .title("K캡처 스크롤 캡처")
        .position(bar_at.x, bar_at.y)
        .inner_size(BAR_SIZE.0, BAR_SIZE.1)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .accept_first_mouse(true)
        .build()
        .context("조작 막대를 만들지 못했습니다")?;
    // 테두리의 어두운 덮개는 선택 화면처럼 메뉴 막대를 덮지 않는다.
    raise(
        &border,
        LogicalPosition::new(info.origin.0, info.origin.1),
        None,
    )?;
    raise(&bar, bar_at, Some(1))?;
    bar.set_focus()?;
    Ok(())
}

/// 선택 창을 감추면서 테두리와 단추를 같은 화면 갱신에 보이게 한다.
fn swap(app: &AppHandle, selectors: Vec<String>) {
    let (done, wait) = channel();
    let handle = app.clone();
    let result = app.run_on_main_thread(move || {
        let windows = selectors
            .iter()
            .map(|label| (label.as_str(), 0.0))
            .chain([(BORDER, 1.0), (BAR, 1.0)]);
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
            let _ = wait.recv_timeout(DRAW_WAIT);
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
fn raise(
    window: &WebviewWindow,
    at: LogicalPosition<f64>,
    above_menu_bar: Option<u8>,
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

fn register_keys(app: &AppHandle) {
    for (key, command) in KEYS {
        let result = app
            .global_shortcut()
            .on_shortcut(key, move |app, _, event| {
                if event.state == ShortcutState::Pressed {
                    send(app, command);
                }
            });
        // 등록하지 못해도 단추와, 막대 창에 있을 때의 키는 쓸 수 있다.
        if let Err(e) = result {
            eprintln!("{key} 키를 등록하지 못했습니다: {e}");
        }
    }
}

fn close(app: &AppHandle) {
    lock(&app.state::<Scrolling>().0).take();
    for (key, _) in KEYS {
        // 다른 프로그램이 키를 다시 받도록 반드시 푼다. 등록하지 못한 키는 실패해도 된다.
        let _ = app.global_shortcut().unregister(key);
    }
    for label in [BORDER, BAR] {
        if let Some(window) = app.get_webview_window(label) {
            // 이미 닫히는 중이면 실패해도 된다.
            let _ = window.destroy();
        }
    }
}

fn publish(app: &AppHandle, progress: Progress) {
    if let Some(active) = lock(&app.state::<Scrolling>().0).as_mut() {
        active.view.progress = progress;
    }
    if let Err(e) = app.emit_to(BAR, "scroll-progress", progress) {
        eprintln!("진행 상황을 보내지 못했습니다: {e}");
    }
}

/// 진행 중인 "다음 쪽".
struct Step {
    /// 입력을 모두 보냈는지 여부.
    sent: Arc<AtomicBool>,
    failed: Arc<AtomicBool>,
    height_before: u32,
    sent_at: Option<Instant>,
    last_growth: Instant,
}

/// 권한이 없을 때의 "다음 쪽"은 권한 설정 열기로 바꾼다.
fn resolve(command: ScrollCommand, can_scroll: bool) -> ScrollCommand {
    match command {
        ScrollCommand::Next if !can_scroll => ScrollCommand::Permission,
        other => other,
    }
}

/// 영역 가운데에 마우스를 두고 한 쪽만큼 스크롤한 뒤 마우스를 되돌린다.
fn scroll_page(center: (f64, f64), distance: i32) -> Result<(), kcapture_platform::InputError> {
    let back = kcapture_platform::pointer_position()?;
    kcapture_platform::warp_pointer(center)?;
    thread::sleep(Duration::from_millis(60));
    let mut left = distance;
    let mut result = Ok(());
    while left > 0 && result.is_ok() {
        let step = left.min(SCROLL_STEP);
        result = kcapture_platform::scroll_down(step);
        left -= step;
        thread::sleep(SCROLL_INTERVAL);
    }
    // 마지막 입력이 전달된 뒤 되돌려, 단추를 이어서 누를 수 있게 한다.
    thread::sleep(Duration::from_millis(120));
    kcapture_platform::warp_pointer(back)?;
    result
}

fn record(
    app: &AppHandle,
    info: &MonitorInfo,
    rect: Rect,
    options: &ShotOptions,
    view: ScrollView,
    commands: &Receiver<ScrollCommand>,
) -> anyhow::Result<()> {
    let settings = Settings::load(&default_config_path()?)?;
    let max_height = settings.scroll.max_height;
    let stitch = Options {
        fixed_top: settings.scroll.fixed_top,
        fixed_bottom: settings.scroll.fixed_bottom,
        max_height,
    };
    let settle_limit = Duration::from_secs(u64::from(settings.scroll.settle_timeout_secs));
    let (x, y, w, h) = view.region;
    let center = (info.origin.0 + x + w / 2.0, info.origin.1 + y + h / 2.0);
    let distance = (h * PAGE_RATIO).round().max(1.0) as i32;

    let (temp, file) = TempRows::create().context("임시 파일을 만들지 못했습니다")?;
    let capturer = system_capturer();
    let target = CaptureTarget::Region {
        monitor: info.id,
        rect,
    };
    let mut source = capturer.watch(&target)?;

    let mut progress = view.progress;
    progress.max_height = max_height;
    let mut shown = Progress::default();
    let mut step: Option<Step> = None;
    // "다음 쪽"을 처리하는 동안만 참이다. 화면을 받는 쪽과 함께 쓴다.
    let scrolling = AtomicBool::new(false);
    let mut split = None;
    // 이번 "다음 쪽"에서 겹침을 못 찾은 횟수.
    let mut lost = 0;
    let mut checked = Instant::now();
    let control = |status: &Status| {
        if status.height > progress.height
            && let Some(step) = &mut step
        {
            step.last_growth = Instant::now();
        }
        progress.height = status.height;
        match status.outcome {
            Some(Outcome::Appended { .. }) => progress.notice = Notice::None,
            Some(Outcome::MaxHeight { .. }) if split.is_none() => progress.notice = Notice::Full,
            Some(Outcome::NoOverlap { failures }) => lost = lost.max(failures),
            _ => {}
        }
        // "다음 쪽"은 입력을 보낸 뒤 화면이 멈추면 끝난다.
        if let Some(current) = &mut step
            && current.sent.load(Ordering::SeqCst)
        {
            let sent_at = *current.sent_at.get_or_insert_with(Instant::now);
            let quiet = sent_at.max(current.last_growth).elapsed() >= SETTLED;
            if quiet || sent_at.elapsed() >= settle_limit.max(SETTLED) {
                if current.failed.load(Ordering::SeqCst) {
                    progress.notice = Notice::Input;
                } else if status.height == current.height_before && lost > 0 {
                    progress.notice = Notice::Lost;
                } else if status.height == current.height_before && progress.notice == Notice::None
                {
                    progress.notice = Notice::End;
                }
                step = None;
            }
        }
        // 권한은 도중에 허용될 수 있어 가끔 다시 확인한다.
        if !progress.can_scroll && checked.elapsed() >= Duration::from_secs(1) {
            progress.can_scroll = is_granted(Permission::Accessibility);
            checked = Instant::now();
        }

        let mut control = Control::Continue;
        let command = commands
            .try_recv()
            .ok()
            .map(|c| resolve(c, progress.can_scroll));
        match command {
            Some(ScrollCommand::Next) if step.is_none() && progress.notice != Notice::Full => {
                progress.notice = Notice::None;
                lost = 0;
                let sent = Arc::new(AtomicBool::new(false));
                let failed = Arc::new(AtomicBool::new(false));
                step = Some(Step {
                    sent: Arc::clone(&sent),
                    failed: Arc::clone(&failed),
                    height_before: status.height,
                    sent_at: None,
                    last_growth: Instant::now(),
                });
                thread::spawn(move || {
                    if let Err(e) = scroll_page(center, distance) {
                        eprintln!("{e}");
                        failed.store(true, Ordering::SeqCst);
                    }
                    sent.store(true, Ordering::SeqCst);
                });
            }
            Some(ScrollCommand::Finish) => control = Control::Finish,
            Some(ScrollCommand::Cancel) => control = Control::Cancel,
            Some(ScrollCommand::Split) => {
                split = Some(max_height);
                progress.notice = Notice::None;
                progress.max_height = 0;
                control = Control::SetMaxHeight(u32::MAX);
            }
            Some(ScrollCommand::Permission) => {
                thread::spawn(|| {
                    if let Err(e) =
                        kcapture_platform::open_permission_settings(Permission::Accessibility)
                    {
                        eprintln!("{e}");
                    }
                });
            }
            _ => {}
        }
        scrolling.store(step.is_some(), Ordering::SeqCst);
        progress.busy = step.is_some();
        progress.saving = control == Control::Finish;
        if progress != shown {
            shown = progress;
            publish(app, progress);
        }
        control
    };
    let started = AtomicBool::new(false);
    let end = run(
        |timeout| {
            let first = !started.swap(true, Ordering::SeqCst);
            source.next_frame(timeout).map(|frame| {
                frame.map(|frame| Shot {
                    frame,
                    scrolling: first || scrolling.load(Ordering::SeqCst),
                })
            })
        },
        stitch,
        BufWriter::new(file),
        Duration::from_secs(5),
        control,
    )?;
    drop(source);
    let End::Done(stitched) = end else {
        println!("스크롤 캡처를 취소했습니다");
        return Ok(());
    };
    let saved = save_stitched(stitched, &settings, options, split)?;
    drop(temp);
    report(app, &settings, &saved);
    Ok(())
}

/// 저장 결과를 알리고, 설정에 따라 클립보드에 복사한다.
fn report(app: &AppHandle, settings: &Settings, saved: &[SavedImage]) {
    for image in saved {
        println!(
            "저장했습니다: {} ({}×{} 픽셀)",
            image.path.display(),
            image.width,
            image.height
        );
    }
    library_window::changed(app);
    let Some(first) = saved.first() else {
        return;
    };
    let bytes = u64::from(first.width) * u64::from(first.height) * 4;
    // 아주 긴 이미지는 메모리를 많이 써서 다시 읽지 않는다.
    let picture = (bytes <= IN_MEMORY_LIMIT)
        .then(|| load_image(&first.path).ok())
        .flatten();
    let mut stored = Stored {
        path: first.path.clone(),
        copied: false,
        warning: None,
    };
    if settings.save.copy_to_clipboard && saved.len() == 1 {
        match &picture {
            Some(frame) => match kcapture_platform::copy_image(frame) {
                Ok(()) => stored.copied = true,
                Err(e) => stored.warning = Some(format!("파일은 저장되었습니다. {e}")),
            },
            None => {
                stored.warning = Some(
                    "파일은 저장되었습니다. 이미지가 매우 길어 클립보드에는 복사하지 않았습니다."
                        .to_owned(),
                );
            }
        }
    }
    // 명령줄 실행은 곧 끝나므로 알림 창을 띄우지 않는다.
    if app.try_state::<gui::Running>().is_some_and(|r| r.once) {
        return;
    }
    if let Some(warning) = &stored.warning {
        notify::show_message(app, "클립보드에 복사하지 못했습니다", warning);
    } else if settings.save.notify_after_save {
        let small = picture.and_then(|f| thumbnail(&f, (144, 96)).ok());
        notify::announce(app, stored, (first.width, first.height), small);
    }
}

/// 캡처 영역 표시가 화면에 그려졌다.
#[tauri::command]
pub fn scroll_drawn(scrolling: State<'_, Scrolling>) {
    if let Some(active) = lock(&scrolling.0).as_ref() {
        // 이미 기다리기를 끝냈으면 받는 쪽이 없어도 된다.
        let _ = active.drawn.send(());
    }
}

/// 테두리와 막대가 처음 그릴 값.
#[tauri::command]
pub fn scroll_view(scrolling: State<'_, Scrolling>) -> Result<ScrollView, String> {
    lock(&scrolling.0)
        .as_ref()
        .map(|a| a.view)
        .ok_or_else(|| "스크롤 캡처가 끝났습니다".to_owned())
}

/// 막대의 단추와 키.
#[tauri::command]
pub fn scroll_command(app: AppHandle, command: ScrollCommand) {
    send(&app, command);
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: (f64, f64) = (1500.0, 900.0);

    #[test]
    fn bar_sits_at_bottom_right_inside_or_outside_small_regions() {
        let at = |region| bar_position(region, SCREEN);
        assert_eq!(at((500.0, 100.0, 600.0, 500.0)), (772.0, 520.0));
        // 낮은 영역은 아래 바깥, 화면 끝이면 위 바깥.
        assert_eq!(at((500.0, 100.0, 600.0, 120.0)), (772.0, 228.0));
        assert_eq!(at((500.0, 780.0, 600.0, 120.0)), (772.0, 700.0));
        // 화면 밖으로 나가지 않는다.
        assert_eq!(at((0.0, 0.0, 100.0, 600.0)).0, 0.0);
    }

    #[test]
    fn keys_only_scroll_or_cancel() {
        assert!(
            KEYS.iter()
                .all(|(_, c)| matches!(c, ScrollCommand::Next | ScrollCommand::Cancel))
        );
        assert_eq!(
            resolve(ScrollCommand::Next, false),
            ScrollCommand::Permission
        );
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
