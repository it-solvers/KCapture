//! 영상 녹화 화면(F7): 시작 대기, 영역 바깥의 빨간 테두리, 작은 조작 버튼, 커서 선택.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::Context;
use kcapture_capture::{ScreenCapturer, system_capturer};
use kcapture_core::file_name::{CaptureKind, candidate_file_name, file_stem};
use kcapture_core::settings::{Settings, default_config_path, default_save_dir};
use kcapture_core::{CaptureTarget, MonitorInfo, Rect};
use kcapture_platform::shortcut_label;
use kcapture_record::{
    Lost, Options, Outcome, Overlay, Recorder, SoundKind, crf, find_ffmpeg, frame_rate, temp_path,
};
use serde::{Deserialize, Serialize};
use tauri::{
    AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, State, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder,
};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

use crate::overlay_window::{self, raise, region_in_view};
use crate::record_adjust::{self, Region};
use crate::record_live;
use crate::record_pointer::ScreenPointer;
use crate::record_safety::{self, Problem};
use crate::record_sound;
use crate::shot::{self, Stored};
use crate::{gui, library_window, notify, select, tray};

const BORDER: &str = "record-border";
const BAR: &str = "record-bar";
/// 커서를 고르는 창.
const CURSOR: &str = "record-cursor";
/// 조작 버튼 창의 크기(화면 좌표). 버튼 아래는 이름표가 보일 자리다.
const BAR_SIZE: (f64, f64) = (240.0, 82.0);
/// 커서를 고르는 창의 크기.
const CURSOR_SIZE: (f64, f64) = (340.0, 336.0);
/// 녹화할 크기를 고르는 창과 그 크기.
const SIZE: &str = "record-size";
const SIZE_SIZE: (f64, f64) = (320.0, 204.0);
/// 버튼 곁에 여는 창들. 한 번에 하나만 연다.
const PANELS: [&str; 2] = [CURSOR, SIZE];
/// 영역과 버튼 사이.
const GAP: f64 = 8.0;
/// 끄기 전에 영상 저장을 기다리는 최대 시간.
const SAVE_WAIT: Duration = Duration::from_secs(120);
/// 테두리 창의 높이. 펼쳐진 메뉴와 macOS의 로그아웃 확인 창(1000)보다 위다.
const TOP_LAYER: u16 = 1000;
/// 화면이 그려지기를 기다리는 최대 시간.
const DRAW_WAIT: Duration = Duration::from_millis(1500);
/// 카운트다운을 시작한 뒤 이 시간이 지나야 "바로 시작"을 받는다. "녹화 시작"을 두 번 누른
/// 것으로 카운트다운을 건너뛰지 않게 한다.
const SKIP_AFTER: Duration = Duration::from_millis(600);
/// 시작 전에 세는 수.
const COUNTDOWN: u8 = 5;
/// 저장 진행 정도를 확인하는 간격.
const PERCENT_POLL: Duration = Duration::from_millis(100);
/// 녹화 상태를 확인하는 간격.
const POLL: Duration = Duration::from_millis(200);
/// 버튼과 단축키에서 보내는 요청.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RecordCommand {
    /// 기다리는 중이면 녹화를 시작한다.
    Start,
    /// 일시정지하거나 이어서 녹화한다.
    Pause,
    /// 끝내고 저장한다. 시작 전이면 취소한다.
    Stop,
    /// 녹화 단축키. 시작 전이면 시작하고, 녹화 중이면 끝낸다.
    Toggle,
    /// 저장하지 않고 끝낸다. 종료 질문에서만 쓴다.
    Discard,
}

/// 녹화 단계.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    /// 시작을 기다리는 중.
    #[default]
    Waiting,
    /// 시작 전에 수를 세는 중.
    Countdown,
    /// 녹화 중(일시정지 포함).
    Recording,
    /// 저장하는 중.
    Saving,
}

/// 테두리, 버튼, 메뉴 막대에 보여 줄 상태.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
pub struct Progress {
    pub phase: Phase,
    /// 카운트다운의 남은 수.
    pub count: u8,
    /// 일시정지를 뺀 녹화 시간(초).
    pub seconds: u64,
    pub paused: bool,
    /// 저장하는 동안 진행한 정도(%).
    pub percent: Option<u8>,
}

/// 테두리와 버튼을 그릴 값. 좌표는 모니터 왼쪽 위 기준의 화면 좌표다.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct RecordView {
    region: (f64, f64, f64, f64),
    progress: Progress,
    /// 화면 좌표 1에 해당하는 픽셀 수. 녹화할 크기를 픽셀로 보여 줄 때 쓴다.
    scale: f64,
}

enum Message {
    Command(RecordCommand),
    /// 테두리가 화면에 그려졌다.
    Drawn,
    /// 손잡이로 영역 고치기를 마쳤다.
    Adjusted,
}

struct Active {
    messages: Sender<Message>,
    view: RecordView,
    monitor: MonitorInfo,
    /// 녹화할 영역(모니터의 물리 픽셀). 시작하기 전까지 고칠 수 있다.
    rect: Rect,
    /// 마지막으로 놓은 크기·커서 창의 자리(화면 좌표).
    panel: Option<Region>,
    /// 저장한 뒤 프로그램을 끝낸다.
    quit: bool,
    /// 영상 저장이 끝나면 알릴 곳.
    saved: Option<Sender<()>>,
}

/// 진행 중인 녹화. 없으면 `None`.
#[derive(Default)]
pub struct Recording(Mutex<Option<Active>>);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// 녹화(시작 전과 저장 중 포함) 중인지 여부.
pub fn is_active(app: &AppHandle) -> bool {
    app.try_state::<Recording>()
        .is_some_and(|r| lock(&r.0).is_some())
}

/// 녹화 중이면 지금 상태를 돌려준다.
pub fn progress(app: &AppHandle) -> Option<Progress> {
    let state = app.try_state::<Recording>()?;
    let active = lock(&state.0);
    active.as_ref().map(|a| a.view.progress)
}

/// 단축키와 메뉴의 요청을 보낸다.
pub fn send(app: &AppHandle, command: RecordCommand) {
    if let Some(active) = lock(&app.state::<Recording>().0).as_ref() {
        // 이미 끝나는 중이면 받는 쪽이 없어도 된다.
        let _ = active.messages.send(Message::Command(command));
    }
}

/// 녹화를 저장한 뒤 프로그램을 끝낸다.
pub fn stop_and_quit(app: &AppHandle) {
    if let Some(active) = lock(&app.state::<Recording>().0).as_mut() {
        active.quit = true;
    }
    send(app, RecordCommand::Stop);
}

/// 시:분:초가 아닌 "몇 분 몇 초" 표시.
fn spoken(seconds: u64) -> String {
    let (minutes, seconds) = (seconds / 60, seconds % 60);
    if minutes > 0 {
        format!("{minutes}분 {seconds}초")
    } else {
        format!("{seconds}초")
    }
}

/// 메뉴의 종료. 녹화 중이면 어떻게 끝낼지 묻는다. 메인 스레드에서 부른다.
pub fn request_quit(app: &AppHandle) {
    let Some(progress) = progress(app).filter(|p| p.phase == Phase::Recording) else {
        stop_and_quit(app);
        return;
    };
    let message = format!(
        "지금 종료하면 {} 분량이 사라질 수 있습니다. 저장하고 종료하면 지금까지의 영상이 보관됩니다.",
        spoken(progress.seconds)
    );
    let buttons = ["저장하고 종료", "계속 녹화", "저장하지 않고 종료"];
    match kcapture_platform::ask("녹화 중입니다. 끝낼까요?", &message, &buttons) {
        Some(1) => {}
        Some(2) => {
            if let Some(active) = lock(&app.state::<Recording>().0).as_mut() {
                active.quit = true;
            }
            send(app, RecordCommand::Discard);
        }
        // 질문할 수 없으면 영상을 지키는 쪽으로 한다.
        _ => stop_and_quit(app),
    }
}

/// OS의 방식으로 끝내려 할 때 묻는다. `system`은 컴퓨터 끄기·로그아웃 때문인지 알린다.
/// 지금 끝내도 되면 참이며, 컴퓨터를 끄는 경우에는 녹화를 저장한 뒤에 돌아온다. 녹화 중에
/// Dock의 "종료"처럼 이 프로그램만 끝내려 하면 메뉴의 종료와 같이 묻고 거짓을 돌려준다.
/// 메인 스레드에서 부른다.
pub fn allow_system_quit(app: &AppHandle, system: bool) -> bool {
    let Some(progress) = progress(app).filter(|p| p.phase == Phase::Recording) else {
        return true;
    };
    // 윈도우는 끄기를 멈추기만 하면 OS가 사용자에게 묻는다.
    if system && kcapture_platform::OS_ASKS_BEFORE_QUIT {
        return false;
    }
    if !system {
        // 끝내기로 답하면 녹화 작업이 저장을 마친 뒤 스스로 프로그램을 끝낸다.
        request_quit(app);
        return false;
    }
    let message = format!(
        "지금 끄면 녹화가 중단됩니다. 중단해도 지금까지 녹화한 {} 분량은 저장합니다.",
        spoken(progress.seconds)
    );
    let buttons = ["녹화 중단하고 끄기", "취소(계속 녹화)"];
    if kcapture_platform::ask("녹화 중입니다. 컴퓨터를 끌까요?", &message, &buttons) == Some(1)
    {
        return false;
    }
    let (saved, wait) = channel();
    if let Some(active) = lock(&app.state::<Recording>().0).as_mut() {
        active.saved = Some(saved);
    }
    send(app, RecordCommand::Stop);
    // 저장이 끝나거나 녹화 작업이 사라지면 돌아온다.
    let _ = wait.recv_timeout(SAVE_WAIT);
    true
}

/// 버튼을 놓을 위치. 영상에 찍히지 않지만 화면을 덜 가리도록 영역 바깥 오른쪽 아래에 두고,
/// 자리가 없으면 위, 그래도 없으면 안쪽 아래에 둔다.
fn bar_position(region: (f64, f64, f64, f64), screen: (f64, f64)) -> (f64, f64) {
    let (x, y, w, h) = region;
    let (bar_w, bar_h) = BAR_SIZE;
    let left = (x + w - bar_w).clamp(0.0, (screen.0 - bar_w).max(0.0));
    let top = if y + h + GAP + bar_h <= screen.1 {
        y + h + GAP
    } else if y - GAP - bar_h >= 0.0 {
        y - GAP - bar_h
    } else {
        y + h - GAP - bar_h
    };
    (left, top.max(0.0))
}

/// 선택한 영역의 녹화를 시작한다. `selectors`는 테두리가 그려진 뒤 닫을 선택 창이다.
pub fn start(app: &AppHandle, info: MonitorInfo, rect: Rect, selectors: Vec<String>) {
    let (messages, receiver) = channel();
    let view = RecordView {
        region: region_in_view(&info, rect),
        progress: Progress::default(),
        scale: f64::from(info.width) / info.logical_size().0,
    };
    {
        let state = app.state::<Recording>();
        let mut active = lock(&state.0);
        if active.is_some() {
            drop(active);
            select::close_windows(app, &selectors);
            return;
        }
        *active = Some(Active {
            messages,
            view,
            monitor: info,
            rect,
            panel: None,
            quit: false,
            saved: None,
        });
    }
    let app = app.clone();
    // 녹화와 창 만들기는 화면 조작 스레드를 막지 않는 곳에서 한다.
    thread::spawn(move || {
        let opened = open_windows(&app, &info, view.region);
        if opened.is_ok() {
            wait_drawn(&receiver);
            overlay_window::swap(&app, selectors.clone(), [BORDER, BAR]);
        }
        select::close_windows(&app, &selectors);
        // 내부 오류로 멈춰도 녹화 화면과 상태를 치워야 다시 녹화할 수 있다.
        let result = catch_unwind(AssertUnwindSafe(|| {
            opened.and_then(|()| record(&app, &info, &receiver))
        }))
        .unwrap_or_else(|_| {
            Err(anyhow::anyhow!(
                "녹화 중 내부 오류가 생겼습니다. 남은 임시 파일은 다음에 켤 때 복구할 수 있습니다"
            ))
        });
        let quit = close(&app);
        if let Err(e) = &result {
            gui::report_error(&app, &format!("{e:#}"));
        }
        if quit {
            app.exit(0);
        } else if result.is_ok() {
            gui::quit_if_once(&app, 0);
        }
    });
}

fn wait_drawn(messages: &Receiver<Message>) {
    let deadline = Instant::now() + DRAW_WAIT;
    while let Some(left) = deadline.checked_duration_since(Instant::now()) {
        // 그려지기 전의 다른 요청은 받지 않는다.
        match messages.recv_timeout(left) {
            Ok(Message::Drawn) => return,
            Ok(Message::Command(_) | Message::Adjusted) => {}
            Err(_) => break,
        }
    }
    eprintln!("녹화 영역 표시가 늦어 선택 화면을 먼저 닫습니다");
}

fn open_windows(
    app: &AppHandle,
    info: &MonitorInfo,
    region: (f64, f64, f64, f64),
) -> anyhow::Result<()> {
    let screen = info.logical_size();
    let origin = LogicalPosition::new(info.origin.0, info.origin.1);
    let window = |label: &str, page: &str, at: LogicalPosition<f64>, size: (f64, f64)| {
        // 보던 프로그램의 키 입력을 빼앗지 않도록 포커스를 받지 않는다.
        WebviewWindowBuilder::new(app, label, WebviewUrl::App(page.into()))
            .title("K캡처 영상 녹화")
            .position(at.x, at.y)
            .inner_size(size.0, size.1)
            .decorations(false)
            .transparent(true)
            .shadow(false)
            .resizable(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .accept_first_mouse(true)
            .focused(false)
            .build()
            .context("녹화 화면을 만들지 못했습니다")
    };
    let border: WebviewWindow = window(BORDER, "record-border.html", origin, screen)?;
    // 테두리 창은 클릭과 스크롤을 아래 창으로 넘긴다.
    border.set_ignore_cursor_events(true)?;
    let (left, top) = bar_position(region, screen);
    let at = LogicalPosition::new(info.origin.0 + left, info.origin.1 + top);
    let bar = window(BAR, "record-bar.html", at, BAR_SIZE)?;
    // 화면에 그리는 커서가 버튼과 메뉴 위에도 보이도록 맨 위에 둔다. 클릭은 아래로 넘어간다.
    raise(&border, origin, Some(TOP_LAYER))?;
    raise(&bar, at, Some(1))?;
    overlay_window::pin(&border, info, (0.0, 0.0), screen)?;
    overlay_window::pin(&bar, info, (left, top), BAR_SIZE)?;
    Ok(())
}

/// 창과 상태를 치운다. 끝난 뒤 프로그램을 꺼야 하면 참이다.
fn close(app: &AppHandle) -> bool {
    let quit = lock(&app.state::<Recording>().0)
        .take()
        .is_some_and(|a| a.quit);
    for label in [BORDER, BAR, CURSOR, SIZE] {
        if let Some(window) = app.get_webview_window(label) {
            // 이미 닫히는 중이면 실패해도 된다.
            let _ = window.destroy();
        }
    }
    tray::show_recording(app);
    quit
}

fn publish(app: &AppHandle, progress: Progress) {
    if let Some(active) = lock(&app.state::<Recording>().0).as_mut() {
        active.view.progress = progress;
    }
    for label in [BORDER, BAR] {
        if let Err(e) = app.emit_to(label, "record-progress", progress) {
            eprintln!("녹화 상태를 보내지 못했습니다: {e}");
        }
    }
    tray::show_recording(app);
}

/// 녹화를 시작하기 전에 어느 창에 있어도 Esc를 받는다. 버리면 키를 다른 프로그램에 돌려준다.
struct CancelKey(AppHandle);

/// 시작 전의 취소 키. 다른 캡처 방식의 취소와 같다.
const CANCEL_KEY: &str = "Escape";

impl CancelKey {
    fn new(app: &AppHandle) -> Self {
        let result = app
            .global_shortcut()
            .on_shortcut(CANCEL_KEY, |app, _, event| {
                if event.state == ShortcutState::Pressed {
                    escape(app);
                }
            });
        // 등록하지 못해도 취소 버튼과 녹화 단축키는 쓸 수 있다.
        if let Err(e) = result {
            eprintln!("{CANCEL_KEY} 키를 등록하지 못했습니다: {e}");
        }
        Self(app.clone())
    }
}

impl Drop for CancelKey {
    fn drop(&mut self) {
        // 등록하지 못했으면 실패해도 된다.
        let _ = self.0.global_shortcut().unregister(CANCEL_KEY);
    }
}

/// 크기·커서 창이 열려 있으면 그것만 닫고, 아니면 녹화를 취소한다.
fn escape(app: &AppHandle) {
    let open: Vec<_> = PANELS
        .iter()
        .filter_map(|l| app.get_webview_window(l))
        .collect();
    if open.is_empty() {
        send(app, RecordCommand::Stop);
        return;
    }
    for window in open {
        // 이미 닫히는 중이면 실패해도 된다.
        let _ = window.destroy();
    }
    if let Err(e) = tell_panel(app, false) {
        eprintln!("녹화 상태를 보내지 못했습니다: {e}");
    }
}

/// 시작 요청을 기다린다. 취소하면 거짓이다.
///
/// 보던 프로그램을 조작할 수 있도록 이때는 녹화 단축키와 Esc 말고는 키를 가져가지 않는다.
fn wait_for_start(messages: &Receiver<Message>, mut adjusted: impl FnMut()) -> bool {
    loop {
        match messages.recv() {
            Ok(Message::Command(RecordCommand::Start | RecordCommand::Toggle)) => return true,
            Ok(Message::Command(RecordCommand::Stop)) | Err(_) => return false,
            Ok(Message::Adjusted) => adjusted(),
            Ok(
                Message::Command(RecordCommand::Pause | RecordCommand::Discard) | Message::Drawn,
            ) => {}
        }
    }
}

/// [`COUNTDOWN`]초를 센다. 그동안 녹화 단축키나 취소 버튼을 누르면 거짓이다. "바로 시작"을
/// 누르면 남은 수를 건너뛰고 참을 돌려준다.
///
/// 영상을 재생할 수 있도록 녹화 단축키와 Esc 말고는 키를 가져가지 않는다.
fn count_down(app: &AppHandle, mut progress: Progress, messages: &Receiver<Message>) -> bool {
    progress.phase = Phase::Countdown;
    let started = Instant::now();
    for count in (1..=COUNTDOWN).rev() {
        progress.count = count;
        publish(app, progress);
        let until = Instant::now() + Duration::from_secs(1);
        while let Some(left) = until.checked_duration_since(Instant::now()) {
            match messages.recv_timeout(left) {
                Ok(Message::Command(RecordCommand::Stop | RecordCommand::Toggle))
                | Err(RecvTimeoutError::Disconnected) => return false,
                Ok(Message::Command(RecordCommand::Start)) if started.elapsed() >= SKIP_AFTER => {
                    return true;
                }
                Ok(_) => {}
                Err(RecvTimeoutError::Timeout) => break,
            }
        }
    }
    true
}

/// 저장 폴더에서 아직 쓰지 않은 파일 이름으로 녹화 설정을 만든다.
fn options(settings: &Settings, ffmpeg: PathBuf) -> anyhow::Result<Options> {
    let folder = match &settings.save.folder {
        Some(folder) => folder.clone(),
        None => default_save_dir()?,
    };
    let stem = file_stem(
        &settings.save.file_name_pattern,
        CaptureKind::Recording,
        shot::now(),
    );
    let (temp, output) = (1..10_000)
        .map(|number| {
            let name = candidate_file_name(&stem, number, "mp4");
            let temp = temp_path(&folder, name.trim_end_matches(".mp4"));
            (temp, folder.join(name))
        })
        .find(|(temp, output)| !temp.exists() && !output.exists())
        .context("저장할 파일 이름을 정하지 못했습니다")?;
    Ok(Options {
        ffmpeg,
        fps: u32::from(settings.video.frame_rate),
        crf: crf(settings.video.quality),
        temp,
        output,
    })
}

/// 지금 녹화할 영역과 화면에 보여 줄 값.
fn selected(app: &AppHandle) -> anyhow::Result<(Rect, RecordView)> {
    lock(&app.state::<Recording>().0)
        .as_ref()
        .map(|a| (a.rect, a.view))
        .context("녹화 중이 아닙니다")
}

/// 시작을 기다리는 동안의 영역. 그 밖의 단계에서는 `None`이다.
fn waiting_region(app: &AppHandle) -> Option<Region> {
    lock(&app.state::<Recording>().0)
        .as_ref()
        .filter(|a| a.view.progress.phase == Phase::Waiting)
        .map(|a| a.view.region)
}

/// 조작 버튼이나 열린 창이 그 지점을 쓰는지 여부. 모서리·변은 창보다 위에 그려지므로 창이 열려
/// 있어도 잡을 수 있다.
fn covered(app: &AppHandle, info: &MonitorInfo, point: (f64, f64)) -> bool {
    let Some(region) = waiting_region(app) else {
        return false;
    };
    let (left, top) = bar_position(region, info.logical_size());
    if record_adjust::contains((left, top, BAR_SIZE.0, BAR_SIZE.1), point) {
        return true;
    }
    let open = PANELS.iter().any(|l| app.get_webview_window(l).is_some());
    let panel = lock(&app.state::<Recording>().0)
        .as_ref()
        .and_then(|a| a.panel);
    open && !record_adjust::on_edge(region, point)
        && panel.is_some_and(|area| record_adjust::contains(area, point))
}

fn record(app: &AppHandle, info: &MonitorInfo, messages: &Receiver<Message>) -> anyhow::Result<()> {
    // 시작 버튼을 누른 뒤에 실패를 알리지 않도록 먼저 확인한다.
    let ffmpeg = find_ffmpeg()?;
    let (rect, view) = selected(app)?;
    let mut progress = view.progress;
    publish(app, progress);
    // 준비하는 동안부터 영상에 들어갈 커서를 화면에 보여 준다. 함수가 끝나면 되돌린다.
    // 손잡이를 잡는 동안에는 원래 커서를 보여 준다.
    let holding = Arc::new(AtomicBool::new(false));
    let show_cursor = |rect: Rect, region: Region| {
        let at = (region.0, region.1);
        record_live::start(app, BORDER, *info, rect, at, Arc::clone(&holding))
    };
    let mut live = Some(show_cursor(rect, view.region));
    // 소리를 가져오지 못해 설정을 열면 영역을 남긴 채 시작 대기로 돌아온다.
    let (rect, settings, sounds) = loop {
        let on_screen = *info;
        let adjuster = record_adjust::start(
            app,
            BORDER,
            info.origin,
            Arc::clone(&holding),
            waiting_region,
            move |app, point| covered(app, &on_screen, point),
        );
        let cancel_key = CancelKey::new(app);
        let started = wait_for_start(messages, || {
            if let Ok((rect, view)) = selected(app) {
                // 앞의 표시가 원래 커서를 되돌린 다음 새 영역으로 다시 시작한다.
                drop(live.take());
                live = Some(show_cursor(rect, view.region));
            }
        });
        drop(adjuster);
        // 시작한 뒤와 소리 질문 창에서는 Esc를 가져가지 않는다.
        drop(cancel_key);
        if !started {
            println!("녹화를 취소했습니다");
            return Ok(());
        }
        for window in PANELS.iter().filter_map(|l| app.get_webview_window(l)) {
            // 이미 닫히는 중이면 실패해도 된다.
            let _ = window.destroy();
        }
        let (rect, _) = selected(app)?;
        // 기다리는 동안 바꾼 커서와 소리 설정까지 읽는다.
        let settings = Settings::load(&default_config_path()?)?;
        // 첫 장면부터 소리가 담기도록 미리 녹음을 시작한다. 시작 전의 소리는 버려진다.
        match record_sound::start(app, &settings.video) {
            record_sound::Start::Ready(sounds) => break (rect, settings, sounds),
            record_sound::Start::Back => {
                // 묻는 동안 눌린 시작 요청으로 바로 다시 시작하지 않는다.
                while messages.try_recv().is_ok() {}
            }
            record_sound::Start::Cancel => {
                println!("녹화를 취소했습니다");
                return Ok(());
            }
        }
    };
    let mut options = options(&settings, ffmpeg)?;
    // 큰 영역은 프레임 속도를 낮춘다. 화면도 그 속도로만 받는다.
    options.fps = frame_rate(rect.w, rect.h, options.fps);
    let target = CaptureTarget::Region {
        monitor: info.id,
        rect,
    };
    if let Some(shortage) = options
        .output
        .parent()
        .and_then(record_safety::not_enough_to_start)
    {
        anyhow::bail!(shortage);
    }
    // 수를 세는 동안 화면 수집을 준비해, 0이 되면 바로 녹화한다.
    let source = system_capturer().watch_at(&target, options.fps)?;
    let overlay = ScreenPointer::new(info, rect, &settings.video).map(|pointer| Overlay {
        ripple: pointer.ripple_size(),
        pointer: Box::new(pointer),
    });
    if settings.video.countdown {
        let _cancel_key = CancelKey::new(app);
        if !count_down(app, progress, messages) {
            println!("녹화를 취소했습니다");
            return Ok(());
        }
    }
    let (temp, output) = (options.temp.clone(), options.output.clone());
    let recorder = Recorder::start(source, sounds, options, overlay)?;
    let mut watch = record_safety::Watch::new(info.id.0, temp.clone());
    // 녹화하는 동안에는 OS가 끝내기 전에 먼저 묻게 한다. 끝나면 되돌린다.
    let _guard = QuitGuard::new(app);
    // 자리를 비워도 녹화가 끊기지 않게, 저장을 마칠 때까지 잠자기와 화면 꺼짐을 막는다.
    let _awake = kcapture_platform::KeepAwake::new("K캡처 화면 녹화");
    let mut discard = false;
    // 이미 알린 끊김과, 답을 기다리는 질문.
    let mut told = Lost::default();
    let mut question: Option<Receiver<Option<usize>>> = None;
    progress.phase = Phase::Recording;
    progress.count = 0;
    publish(app, progress);
    while !recorder.is_finished() {
        let mut next = progress;
        match watch.check() {
            Some(Problem::Stop(reason)) => {
                recorder.interrupt(reason);
                break;
            }
            Some(Problem::Pause(reason)) if !next.paused => {
                next.paused = true;
                recorder.pause();
                let message = format!("{reason}. 이어서 녹화하려면 일시정지 단축키를 누르세요.");
                notify::show_message(app, "녹화를 일시정지했습니다", &message);
            }
            Some(Problem::Pause(_)) | None => {}
        }
        // 묻는 동안에도 녹화와 다른 요청의 처리는 이어 간다.
        if let Some(wait) = &question {
            match wait.try_recv() {
                Ok(Some(1)) => break,
                Ok(_) | Err(TryRecvError::Disconnected) => question = None,
                Err(TryRecvError::Empty) => {}
            }
        } else {
            let lost = recorder.status().lost;
            let kind = if lost.system && !told.system {
                told.system = true;
                Some(SoundKind::System)
            } else if lost.microphone && !told.microphone {
                told.microphone = true;
                Some(SoundKind::Microphone)
            } else {
                None
            };
            if let Some(kind) = kind {
                question = Some(record_sound::ask_lost(app, kind, &spoken(progress.seconds)));
            }
        }
        match messages.recv_timeout(POLL) {
            Ok(Message::Command(RecordCommand::Stop | RecordCommand::Toggle))
            | Err(RecvTimeoutError::Disconnected) => {
                break;
            }
            Ok(Message::Command(RecordCommand::Discard)) => {
                discard = true;
                break;
            }
            Ok(Message::Command(RecordCommand::Pause)) => {
                next.paused = !next.paused;
                if next.paused {
                    recorder.pause();
                } else {
                    recorder.resume();
                }
            }
            Ok(Message::Command(RecordCommand::Start) | Message::Drawn | Message::Adjusted)
            | Err(RecvTimeoutError::Timeout) => {}
        }
        next.seconds = recorder.status().elapsed.as_secs();
        if next != progress {
            progress = next;
            publish(app, progress);
        }
    }
    progress.phase = Phase::Saving;
    publish(app, progress);
    recorder.request_stop();
    // 소리를 합치는 동안 진행한 정도를 보여 준다.
    while !recorder.is_finished() {
        let percent = recorder.status().finishing;
        if percent != progress.percent {
            progress.percent = percent;
            publish(app, progress);
        }
        thread::sleep(PERCENT_POLL);
    }
    let stopped = recorder.stop();
    if stopped.is_err() {
        // 저장 실패 안내를 볼 수 있도록 끝내기를 그만둔다.
        keep_running(app);
    }
    if let Some(saved) = lock(&app.state::<Recording>().0)
        .as_mut()
        .and_then(|a| a.saved.take())
    {
        // 기다리기를 끝냈으면 받는 쪽이 없어도 된다.
        let _ = saved.send(());
    }
    let outcome = match stopped {
        Ok(outcome) => outcome,
        Err(e) if discard => {
            // 버리기로 한 녹화다. 임시 파일이 없으면 지울 것도 없다.
            let _ = kcapture_record::discard(&temp);
            println!("저장하지 않고 끝냈습니다: {e}");
            return Ok(());
        }
        Err(e) if std::fs::metadata(&temp).is_ok_and(|m| m.len() > 0) => {
            let video = notify::UnsavedVideo {
                temp,
                output,
                notify: settings.save.notify_after_save,
            };
            notify::show_video_failure(app, &e.to_string(), video);
            return Ok(());
        }
        // 남은 것이 없으면 다시 저장할 수 없으므로 오류만 알린다.
        Err(e) => return Err(e.into()),
    };
    if discard {
        std::fs::remove_file(&outcome.path)?;
        println!("저장하지 않고 끝냈습니다");
        return Ok(());
    }
    record_sound::report(app, &outcome, told != Lost::default());
    report(app, &settings, &outcome, *info);
    Ok(())
}

/// 살아 있는 동안 OS가 묻지 않고 프로그램을 끝내지 못하게 한다.
///
/// macOS는 Dock에 없는 메뉴 막대 앱을 로그아웃을 되돌릴 수 없게 된 뒤에야 끝낸다. 질문 창을
/// 띄우고 로그아웃을 취소할 수 있도록, 살아 있는 동안에는 Dock에 보이는 앱으로 바꾼다.
struct QuitGuard<'a> {
    app: &'a AppHandle,
}

impl<'a> QuitGuard<'a> {
    fn new(app: &'a AppHandle) -> Self {
        kcapture_platform::set_sudden_termination(false);
        show_in_dock(app, true);
        Self { app }
    }
}

impl Drop for QuitGuard<'_> {
    fn drop(&mut self) {
        show_in_dock(self.app, false);
        kcapture_platform::set_sudden_termination(true);
    }
}

/// Dock에 보이는 앱과 메뉴 막대 앱을 오간다. macOS가 아니면 아무것도 하지 않는다.
fn show_in_dock(app: &AppHandle, shown: bool) {
    #[cfg(target_os = "macos")]
    {
        let policy = if shown {
            tauri::ActivationPolicy::Regular
        } else {
            tauri::ActivationPolicy::Accessory
        };
        if let Err(e) = app.set_activation_policy(policy) {
            eprintln!("Dock 표시를 바꾸지 못했습니다: {e}");
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (app, shown);
}

/// 녹화를 마친 뒤에도 프로그램을 끄지 않게 한다.
fn keep_running(app: &AppHandle) {
    if let Some(active) = lock(&app.state::<Recording>().0).as_mut() {
        active.quit = false;
    }
}

/// 저장 결과를 알린다.
fn report(app: &AppHandle, settings: &Settings, outcome: &Outcome, monitor: MonitorInfo) {
    println!(
        "저장했습니다: {} (길이 {}초)",
        outcome.path.display(),
        outcome.duration.as_secs()
    );
    library_window::changed(app);
    if let Some(reason) = &outcome.interrupted {
        let message = format!(
            "{reason}. 그때까지의 영상은 저장했습니다: {}",
            outcome.path.display()
        );
        notify::show_message(app, "녹화가 중단되었습니다", &message);
    } else if settings.save.notify_after_save {
        let stored = Stored {
            path: outcome.path.clone(),
            copied: false,
            warning: None,
        };
        notify::announce_video(app, stored, outcome.duration, Some(monitor));
    }
}

/// 버튼 곁에 여는 창의 위치. 버튼 위에 두고, 자리가 없으면 아래에 둔다.
fn panel_position(bar: (f64, f64), screen: (f64, f64), size: (f64, f64)) -> (f64, f64) {
    let (width, height) = size;
    let left = (bar.0 + BAR_SIZE.0 - width).clamp(0.0, (screen.0 - width).max(0.0));
    let above = bar.1 - height - GAP;
    let top = if above >= 0.0 {
        above
    } else {
        (bar.1 + BAR_SIZE.1 + GAP).min((screen.1 - height).max(0.0))
    };
    (left, top)
}

/// 커서를 고르는 창을 열거나 닫는다. 녹화를 시작하기 전에만 연다.
#[tauri::command]
pub async fn record_cursor(app: AppHandle) -> Result<(), String> {
    let page = "record-cursor.html";
    toggle_panel(&app, CURSOR, page, "K캡처 커서 선택", CURSOR_SIZE)
}

/// 녹화할 크기를 고르는 창을 열거나 닫는다. 녹화를 시작하기 전에만 연다.
#[tauri::command]
pub async fn record_size(app: AppHandle) -> Result<(), String> {
    let page = "record-size.html";
    toggle_panel(&app, SIZE, page, "K캡처 녹화 크기", SIZE_SIZE)
}

/// `label` 창이 열려 있으면 닫고, 아니면 다른 창을 닫은 뒤 버튼 곁에 연다.
fn toggle_panel(
    app: &AppHandle,
    label: &'static str,
    page: &str,
    title: &str,
    size: (f64, f64),
) -> Result<(), String> {
    if let Some(window) = app.get_webview_window(label) {
        window.destroy().map_err(|e| e.to_string())?;
        return tell_panel(app, false);
    }
    if progress(app).is_none_or(|p| p.phase != Phase::Waiting) {
        return Ok(());
    }
    for other in PANELS.iter().filter_map(|l| app.get_webview_window(l)) {
        other.destroy().map_err(|e| e.to_string())?;
    }
    let bar = app
        .get_webview_window(BAR)
        .ok_or("녹화 조작 버튼이 없습니다")?;
    let monitor = bar
        .current_monitor()
        .map_err(|e| e.to_string())?
        .ok_or("모니터를 찾지 못했습니다")?;
    let scale = monitor.scale_factor();
    let origin = monitor.position().to_logical::<f64>(scale);
    let screen = monitor.size().to_logical::<f64>(scale);
    let at = bar
        .outer_position()
        .map_err(|e| e.to_string())?
        .to_logical::<f64>(scale);
    let (left, top) = panel_position(
        (at.x - origin.x, at.y - origin.y),
        (screen.width, screen.height),
        size,
    );
    let place = LogicalPosition::new(origin.x + left, origin.y + top);
    let window = WebviewWindowBuilder::new(app, label, WebviewUrl::App(page.into()))
        .title(title)
        .position(place.x, place.y)
        .inner_size(size.0, size.1)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .accept_first_mouse(true)
        .focused(false)
        .build()
        .map_err(|e| e.to_string())?;
    raise(&window, place, Some(2)).map_err(|e| e.to_string())?;
    // `raise`는 창을 숨긴 채 옮기므로 다시 보이게 한다.
    overlay_window::swap(app, Vec::new(), [label, BAR]);
    tell_panel(app, true)
}

/// 테두리 창에 크기·커서 창이 열렸는지 알린다. 열려 있으면 안내가 그 창을 가리지 않게 감춘다.
fn tell_panel(app: &AppHandle, open: bool) -> Result<(), String> {
    app.emit_to(BORDER, "record-panel", open)
        .map_err(|e| e.to_string())
}

/// 열린 창을 `region` 곁의 버튼을 기준으로 놓는다.
fn place_panel(
    panel: &WebviewWindow,
    info: &MonitorInfo,
    region: Region,
    size: (f64, f64),
) -> Result<(), String> {
    let screen = info.logical_size();
    let (left, top) = panel_position(bar_position(region, screen), screen, size);
    if let Some(active) = lock(&panel.app_handle().state::<Recording>().0).as_mut() {
        active.panel = Some((left, top, size.0, size.1));
    }
    let at = LogicalPosition::new(info.origin.0 + left, info.origin.1 + top);
    panel.set_position(at).map_err(|e| e.to_string())
}

/// 버튼 곁에 연 창의 높이를 내용에 맞추고 다시 놓는다. 화면보다 높게는 하지 않는다.
#[tauri::command]
pub fn record_panel_fit(window: WebviewWindow, height: f64) -> Result<(), String> {
    let app = window.app_handle();
    let (_, view) = selected(app).map_err(|e| e.to_string())?;
    let info = lock(&app.state::<Recording>().0)
        .as_ref()
        .map(|a| a.monitor)
        .ok_or("녹화 중이 아닙니다")?;
    let width = if window.label() == CURSOR {
        CURSOR_SIZE.0
    } else {
        SIZE_SIZE.0
    };
    let height = height.ceil().clamp(1.0, info.logical_size().1);
    window
        .set_size(LogicalSize::new(width, height))
        .map_err(|e| e.to_string())?;
    place_panel(&window, &info, view.region, (width, height))
}

/// 크기 창에 그릴 값.
#[derive(Debug, Serialize)]
pub struct SizeView {
    /// 녹화할 영역의 가로·세로 픽셀.
    width: u32,
    height: u32,
    /// 저장해 둔 크기.
    presets: Vec<(u32, u32)>,
}

/// 왼쪽 위를 지키며 영역을 `width`×`height` 픽셀로 바꾼다. 화면보다 크면 줄이고, 화면 밖으로
/// 나가면 안으로 옮긴다.
fn resized(info: &MonitorInfo, rect: Rect, width: u32, height: u32) -> Rect {
    let w = width.clamp(1, info.width.max(1));
    let h = height.clamp(1, info.height.max(1));
    let inside = |at: i32, length: u32, screen: u32| {
        at.clamp(0, i32::try_from(screen - length).unwrap_or(i32::MAX))
    };
    let image = Rect {
        x: inside(rect.x, w, info.width.max(1)),
        y: inside(rect.y, h, info.height.max(1)),
        w,
        h,
    };
    // 손잡이로 고칠 때와 같이 너무 작은 영역은 키운다.
    let region = region_in_view(info, image);
    if region.2 < record_adjust::MIN_SIDE || region.3 < record_adjust::MIN_SIDE {
        record_adjust::image_rect(info, region)
    } else {
        image
    }
}

/// 크기 창이 처음 그릴 값.
#[tauri::command(async)]
pub fn record_size_view(app: AppHandle) -> Result<SizeView, String> {
    let (rect, _) = selected(&app).map_err(|e| e.to_string())?;
    let settings = default_config_path()
        .and_then(|path| Settings::load(&path))
        .map_err(|e| e.to_string())?;
    Ok(SizeView {
        width: rect.w,
        height: rect.h,
        presets: select::presets(&settings),
    })
}

/// 녹화할 영역의 크기를 바꾸고 테두리와 버튼을 따라 옮긴다. 맞춘 크기를 돌려준다.
#[tauri::command]
pub fn record_set_size(app: AppHandle, width: u32, height: u32) -> Result<(u32, u32), String> {
    let info = lock(&app.state::<Recording>().0)
        .as_ref()
        .map(|a| (a.monitor, a.rect))
        .ok_or("녹화 중이 아닙니다")?;
    let rect = resized(&info.0, info.1, width, height);
    let region = apply_rect(&app, rect, true)?;
    app.emit_to(BORDER, "record-region", region)
        .map_err(|e| e.to_string())?;
    Ok((rect.w, rect.h))
}

/// 지금 크기를 프리셋으로 저장하고 목록을 돌려준다.
#[tauri::command(async)]
pub fn record_save_preset(width: u32, height: u32) -> Result<Vec<(u32, u32)>, String> {
    select::add_preset(width, height).map(|settings| select::presets(&settings))
}

/// 녹화할 영역을 `rect`로 바꾸고 버튼과 열린 창을 옮긴 뒤 화면 좌표의 영역을 돌려준다. `done`은 고치기를
/// 마쳤는지 알린다. 시작을 기다리는 동안에만 바뀐다.
fn apply_rect(app: &AppHandle, rect: Rect, done: bool) -> Result<Region, String> {
    let (fitted, info) = {
        let state = app.state::<Recording>();
        let mut active = lock(&state.0);
        let active = active
            .as_mut()
            .filter(|a| a.view.progress.phase == Phase::Waiting)
            .ok_or("지금은 영역을 바꿀 수 없습니다")?;
        let info = active.monitor;
        active.rect = rect;
        active.view.region = region_in_view(&info, rect);
        if done {
            // 이미 기다리기를 끝냈으면 받는 쪽이 없어도 된다.
            let _ = active.messages.send(Message::Adjusted);
        }
        (active.view.region, info)
    };
    if let Some(bar) = app.get_webview_window(BAR) {
        let (left, top) = bar_position(fitted, info.logical_size());
        let at = LogicalPosition::new(info.origin.0 + left, info.origin.1 + top);
        bar.set_position(at).map_err(|e| e.to_string())?;
    }
    // 열려 있는 창은 옮겨 간 버튼을 따라간다.
    for panel in PANELS.iter().filter_map(|l| app.get_webview_window(l)) {
        let scale = panel.scale_factor().map_err(|e| e.to_string())?;
        let size = panel
            .inner_size()
            .map_err(|e| e.to_string())?
            .to_logical::<f64>(scale);
        place_panel(&panel, &info, fitted, (size.width, size.height))?;
    }
    // 손잡이로 바꾼 크기를 크기 창에도 보여 준다.
    app.emit_to(SIZE, "record-size-changed", (rect.w, rect.h))
        .map_err(|e| e.to_string())?;
    Ok(fitted)
}

/// 테두리가 화면에 그려졌다.
#[tauri::command]
pub fn record_drawn(recording: State<'_, Recording>) {
    if let Some(active) = lock(&recording.0).as_ref() {
        // 이미 기다리기를 끝냈으면 받는 쪽이 없어도 된다.
        let _ = active.messages.send(Message::Drawn);
    }
}

/// 손잡이로 고친 영역을 받아 버튼을 따라 옮기고, 맞춘 영역을 돌려준다. `done`은 끌기를
/// 마쳤는지 알린다. 시작을 기다리는 동안에만 바뀐다.
#[tauri::command]
pub fn record_region(app: AppHandle, region: Region, done: bool) -> Result<Region, String> {
    let info = lock(&app.state::<Recording>().0)
        .as_ref()
        .map(|a| a.monitor)
        .ok_or("녹화 중이 아닙니다")?;
    apply_rect(&app, record_adjust::image_rect(&info, region), done)
}

/// 테두리와 버튼이 처음 그릴 값.
#[tauri::command]
pub fn record_view(recording: State<'_, Recording>) -> Result<RecordView, String> {
    lock(&recording.0)
        .as_ref()
        .map(|a| a.view)
        .ok_or_else(|| "녹화 중이 아닙니다".to_owned())
}

/// 녹화를 시작하는 단축키의 표기.
#[tauri::command]
pub fn record_start_key() -> Result<String, String> {
    let settings = default_config_path()
        .and_then(|path| Settings::load(&path))
        .map_err(|e| e.to_string())?;
    Ok(shortcut_label(&settings.hotkeys.record))
}

/// 조작 버튼의 요청.
#[tauri::command]
pub fn record_command(app: AppHandle, command: RecordCommand) {
    send(&app, command);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_panel_opens_above_the_bar_or_below() {
        let screen = (1500.0, 900.0);
        let at = |bar| panel_position(bar, screen, CURSOR_SIZE);
        assert_eq!(at((660.0, 508.0)), (560.0, 164.0));
        assert_eq!(at((0.0, 100.0)), (0.0, 190.0));
    }

    #[test]
    fn chosen_size_keeps_the_corner_and_stays_on_screen() {
        let info = MonitorInfo {
            id: kcapture_core::MonitorId(1),
            width: 3000,
            height: 2000,
            scale: 2.0,
            is_primary: true,
            is_builtin: true,
            origin: (0.0, 0.0),
        };
        let from = Rect {
            x: 200,
            y: 100,
            w: 640,
            h: 480,
        };
        let to = |w, h| {
            let r = resized(&info, from, w, h);
            (r.x, r.y, r.w, r.h)
        };
        assert_eq!(to(1280, 720), (200, 100, 1280, 720));
        // 오른쪽·아래로 넘치면 안으로 옮기고, 화면보다 크면 줄인다.
        assert_eq!(to(2900, 1950), (100, 50, 2900, 1950));
        assert_eq!(to(9000, 9000), (0, 0, 3000, 2000));
        // 손잡이로 고칠 수 있는 가장 작은 크기(화면 좌표 40) 아래로는 줄지 않는다.
        assert_eq!(to(10, 10), (200, 100, 80, 80));
    }

    #[test]
    fn bar_stays_outside_the_recorded_area_when_possible() {
        let screen = (1500.0, 900.0);
        let at = |region| bar_position(region, screen);
        assert_eq!(at((100.0, 100.0, 800.0, 400.0)), (660.0, 508.0));
        // 아래에 자리가 없으면 위, 화면 전체면 안쪽 아래.
        assert_eq!(at((100.0, 300.0, 800.0, 590.0)), (660.0, 210.0));
        assert_eq!(at((0.0, 0.0, 1500.0, 900.0)), (1260.0, 810.0));
    }
}
