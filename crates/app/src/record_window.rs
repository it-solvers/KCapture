//! 영상 녹화 화면(F7): 시작 대기, 영역 바깥의 빨간 테두리, 작은 조작 단추, 커서 선택.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::Context;
use kcapture_capture::{ScreenCapturer, system_capturer};
use kcapture_core::file_name::{CaptureKind, file_stem, numbered_file_name};
use kcapture_core::settings::{Settings, default_config_path, default_save_dir};
use kcapture_core::{CaptureTarget, MonitorInfo, Rect};
use kcapture_record::{Options, Outcome, Overlay, Recorder, crf, find_ffmpeg, temp_path};
use serde::{Deserialize, Serialize};
use tauri::{
    AppHandle, Emitter, LogicalPosition, Manager, State, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder,
};

use crate::overlay_window::{self, raise, region_in_view};
use crate::record_live;
use crate::record_pointer::ScreenPointer;
use crate::shot::{self, Stored};
use crate::{gui, library_window, notify, select, tray};

const BORDER: &str = "record-border";
const BAR: &str = "record-bar";
/// 커서를 고르는 창.
const CURSOR: &str = "record-cursor";
/// 조작 단추 창의 크기(화면 좌표).
const BAR_SIZE: (f64, f64) = (240.0, 56.0);
/// 커서를 고르는 창의 크기.
const CURSOR_SIZE: (f64, f64) = (340.0, 300.0);
/// 영역과 단추 사이.
const GAP: f64 = 8.0;
/// 테두리 창의 높이. 펼쳐진 메뉴보다 위다.
const TOP_LAYER: u8 = 200;
/// 화면이 그려지기를 기다리는 최대 시간.
const DRAW_WAIT: Duration = Duration::from_millis(1500);
/// 시작 전에 세는 수.
const COUNTDOWN: u8 = 5;
/// 녹화 상태를 확인하는 간격.
const POLL: Duration = Duration::from_millis(200);
/// 단추와 단축키에서 보내는 요청.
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

/// 테두리, 단추, 메뉴 막대에 보여 줄 상태.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
pub struct Progress {
    pub phase: Phase,
    /// 카운트다운의 남은 수.
    pub count: u8,
    /// 일시정지를 뺀 녹화 시간(초).
    pub seconds: u64,
    pub paused: bool,
}

/// 테두리와 단추를 그릴 값. 좌표는 모니터 왼쪽 위 기준의 화면 좌표다.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct RecordView {
    region: (f64, f64, f64, f64),
    progress: Progress,
}

enum Message {
    Command(RecordCommand),
    /// 테두리가 화면에 그려졌다.
    Drawn,
}

struct Active {
    messages: Sender<Message>,
    view: RecordView,
    /// 저장한 뒤 프로그램을 끝낸다.
    quit: bool,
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

/// 단추를 놓을 위치. 영상에 찍히지 않지만 화면을 덜 가리도록 영역 바깥 오른쪽 아래에 두고,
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
            quit: false,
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
        let result = opened.and_then(|()| record(&app, &info, rect, view, &receiver));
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
            Ok(Message::Command(_)) => {}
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
    // 화면에 그리는 커서가 단추와 메뉴 위에도 보이도록 맨 위에 둔다. 클릭은 아래로 넘어간다.
    raise(&border, origin, Some(TOP_LAYER))?;
    raise(&bar, at, Some(1))?;
    Ok(())
}

/// 창과 상태를 치운다. 끝난 뒤 프로그램을 꺼야 하면 참이다.
fn close(app: &AppHandle) -> bool {
    let quit = lock(&app.state::<Recording>().0)
        .take()
        .is_some_and(|a| a.quit);
    for label in [BORDER, BAR, CURSOR] {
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

/// 시작 요청을 기다린다. 취소하면 거짓이다.
///
/// 보던 프로그램을 조작할 수 있도록 이때는 녹화 단축키 말고는 키를 가져가지 않는다.
fn wait_for_start(messages: &Receiver<Message>) -> bool {
    loop {
        match messages.recv() {
            Ok(Message::Command(RecordCommand::Start | RecordCommand::Toggle)) => return true,
            Ok(Message::Command(RecordCommand::Stop)) | Err(_) => return false,
            Ok(Message::Command(RecordCommand::Pause) | Message::Drawn) => {}
        }
    }
}

/// [`COUNTDOWN`]초를 센다. 그동안 녹화 단축키나 취소 단추를 누르면 거짓이다.
///
/// 영상을 재생할 수 있도록 다른 키는 가져가지 않는다.
fn count_down(app: &AppHandle, mut progress: Progress, messages: &Receiver<Message>) -> bool {
    progress.phase = Phase::Countdown;
    for count in (1..=COUNTDOWN).rev() {
        progress.count = count;
        publish(app, progress);
        let until = Instant::now() + Duration::from_secs(1);
        while let Some(left) = until.checked_duration_since(Instant::now()) {
            match messages.recv_timeout(left) {
                Ok(Message::Command(RecordCommand::Stop | RecordCommand::Toggle))
                | Err(RecvTimeoutError::Disconnected) => return false,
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
            let name = numbered_file_name(&stem, number, "mp4");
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

fn record(
    app: &AppHandle,
    info: &MonitorInfo,
    rect: Rect,
    view: RecordView,
    messages: &Receiver<Message>,
) -> anyhow::Result<()> {
    // 시작 단추를 누른 뒤에 실패를 알리지 않도록 먼저 확인한다.
    let ffmpeg = find_ffmpeg()?;
    let mut progress = view.progress;
    publish(app, progress);
    // 준비하는 동안부터 영상에 들어갈 커서를 화면에 보여 준다. 함수가 끝나면 되돌린다.
    let region_at = (view.region.0, view.region.1);
    let _live = record_live::start(app, BORDER, *info, rect, region_at);
    if !wait_for_start(messages) {
        println!("녹화를 취소했습니다");
        return Ok(());
    }
    if let Some(window) = app.get_webview_window(CURSOR) {
        // 이미 닫히는 중이면 실패해도 된다.
        let _ = window.destroy();
    }
    // 기다리는 동안 바꾼 커서 설정까지 읽는다.
    let settings = Settings::load(&default_config_path()?)?;
    let options = options(&settings, ffmpeg)?;
    let target = CaptureTarget::Region {
        monitor: info.id,
        rect,
    };
    // 수를 세는 동안 화면 수집을 준비해, 0이 되면 바로 녹화한다.
    let source = system_capturer().watch_at(&target, options.fps)?;
    let overlay = ScreenPointer::new(info, rect, &settings.video).map(|pointer| Overlay {
        ripple: pointer.ripple_size(),
        pointer: Box::new(pointer),
    });
    if settings.video.countdown && !count_down(app, progress, messages) {
        println!("녹화를 취소했습니다");
        return Ok(());
    }
    let recorder = Recorder::start(source, options, overlay)?;
    progress.phase = Phase::Recording;
    progress.count = 0;
    publish(app, progress);
    while !recorder.is_finished() {
        let mut next = progress;
        match messages.recv_timeout(POLL) {
            Ok(Message::Command(RecordCommand::Stop | RecordCommand::Toggle))
            | Err(RecvTimeoutError::Disconnected) => {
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
            Ok(Message::Command(RecordCommand::Start) | Message::Drawn)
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
    let outcome = recorder.stop()?;
    report(app, &settings, &outcome);
    Ok(())
}

/// 저장 결과를 알린다.
fn report(app: &AppHandle, settings: &Settings, outcome: &Outcome) {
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
        notify::announce_video(app, stored, outcome.duration);
    }
}

/// 커서를 고르는 창의 위치. 단추 위에 두고, 자리가 없으면 아래에 둔다.
fn cursor_position(bar: (f64, f64), screen: (f64, f64)) -> (f64, f64) {
    let (width, height) = CURSOR_SIZE;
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
    if let Some(window) = app.get_webview_window(CURSOR) {
        return window.destroy().map_err(|e| e.to_string());
    }
    if progress(&app).is_none_or(|p| p.phase != Phase::Waiting) {
        return Ok(());
    }
    let bar = app
        .get_webview_window(BAR)
        .ok_or("녹화 조작 단추가 없습니다")?;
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
    let (left, top) = cursor_position(
        (at.x - origin.x, at.y - origin.y),
        (screen.width, screen.height),
    );
    let place = LogicalPosition::new(origin.x + left, origin.y + top);
    let page = WebviewUrl::App("record-cursor.html".into());
    let window = WebviewWindowBuilder::new(&app, CURSOR, page)
        .title("K캡처 커서 선택")
        .position(place.x, place.y)
        .inner_size(CURSOR_SIZE.0, CURSOR_SIZE.1)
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
    overlay_window::swap(&app, Vec::new(), [CURSOR, BAR]);
    Ok(())
}

/// 테두리가 화면에 그려졌다.
#[tauri::command]
pub fn record_drawn(recording: State<'_, Recording>) {
    if let Some(active) = lock(&recording.0).as_ref() {
        // 이미 기다리기를 끝냈으면 받는 쪽이 없어도 된다.
        let _ = active.messages.send(Message::Drawn);
    }
}

/// 테두리와 단추가 처음 그릴 값.
#[tauri::command]
pub fn record_view(recording: State<'_, Recording>) -> Result<RecordView, String> {
    lock(&recording.0)
        .as_ref()
        .map(|a| a.view)
        .ok_or_else(|| "녹화 중이 아닙니다".to_owned())
}

/// 조작 단추의 요청.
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
        assert_eq!(cursor_position((660.0, 508.0), screen), (560.0, 200.0));
        assert_eq!(cursor_position((0.0, 100.0), screen), (0.0, 164.0));
    }

    #[test]
    fn bar_stays_outside_the_recorded_area_when_possible() {
        let screen = (1500.0, 900.0);
        let at = |region| bar_position(region, screen);
        assert_eq!(at((100.0, 100.0, 800.0, 400.0)), (660.0, 508.0));
        // 아래에 자리가 없으면 위, 화면 전체면 안쪽 아래.
        assert_eq!(at((100.0, 300.0, 800.0, 590.0)), (660.0, 236.0));
        assert_eq!(at((0.0, 0.0, 1500.0, 900.0)), (1260.0, 836.0));
    }
}
