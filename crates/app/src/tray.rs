//! 메뉴 막대 아이콘과 전역 단축키(F10).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use anyhow::Context;
use kcapture_capture::{ScreenCapturer, system_capturer};
use kcapture_core::CaptureTarget;
use kcapture_core::settings::{HotkeySettings, Settings, default_config_path};
use kcapture_platform::Permission;
use tauri::Manager;
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{App, AppHandle};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

use crate::cli::ShotOptions;
use crate::record_window::{self, Phase, RecordCommand};
use crate::select::{self, Purpose, StartMode};
use crate::{
    gui, library_window, notify, onboarding, record_recovery, scroll_window, settings_window,
};

/// 메뉴나 알림 창이 사라진 뒤에 화면을 찍도록 기다리는 시간.
const SETTLE: Duration = Duration::from_millis(200);
/// 메뉴에서 시작했을 때 기다리는 시간. 윈도우는 메뉴와 아이콘 팝업(^)이 서서히 사라져 더 오래
/// 기다린다.
const MENU_SETTLE: Duration = Duration::from_millis(if cfg!(windows) { 700 } else { 200 });

/// 메뉴와 단축키로 하는 일.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    Region,
    FullScreen,
    FixedSize,
    Scroll,
    Record,
    /// 녹화 일시정지·계속. 녹화 중 메뉴에만 있다.
    Pause,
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
    fn hotkey(self, keys: &HotkeySettings) -> Option<&str> {
        match self {
            Self::Region => Some(&keys.region_capture),
            Self::FullScreen => Some(&keys.full_screen_capture),
            Self::FixedSize => Some(&keys.fixed_size_capture),
            Self::Scroll => Some(&keys.scroll_capture),
            Self::Record => Some(&keys.record),
            Self::Pause => Some(&keys.pause_record),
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

/// 평소 메뉴에는 없지만 단축키는 받는 일. (일, 이름)
const HIDDEN_KEYS: [(Action, &str); 1] = [(Action::Pause, "녹화 일시정지·계속")];

/// 녹화를 시작하기 전의 취소 메뉴.
const CANCEL_ID: &str = "cancel-record";
/// 앱이 켜진 뒤 남은 녹화를 묻기까지 기다리는 시간.
const RECOVERY_DELAY: Duration = Duration::from_secs(2);
/// 영역 선택 캡처를 시작한다. 목록 화면의 버튼에서 쓴다.
pub fn start_region(app: &AppHandle) {
    perform(app, Action::Region, SETTLE);
}

/// 녹화할 영역을 고른다. 목록 화면의 버튼에서 쓴다.
pub fn start_record(app: &AppHandle) {
    perform(app, Action::Record, SETTLE);
}

/// 캡처가 겹쳐 실행되지 않게 한다.
static CAPTURING: AtomicBool = AtomicBool::new(false);

/// `settle`은 화면을 찍기 전에 기다리는 시간이다.
fn perform(app: &AppHandle, action: Action, settle: Duration) {
    if action == Action::Quit {
        // 녹화 중이면 저장한 뒤에 끝낸다.
        if record_window::is_active(app) {
            record_window::request_quit(app);
        } else {
            app.exit(0);
        }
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
    // 녹화 중에는 녹화 키만 받고, 다른 캡처는 시작하지 않는다.
    if record_window::is_active(app) {
        match action {
            Action::Record => record_window::send(app, RecordCommand::Toggle),
            Action::Pause => record_window::send(app, RecordCommand::Pause),
            _ => {}
        }
        return;
    }
    if action == Action::Pause {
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
        // 작업이 내부 오류로 멈춰도 다음 캡처를 받을 수 있게 표시를 되돌린다.
        let _busy = Busy;
        if !kcapture_platform::is_granted(Permission::ScreenCapture) {
            ask_screen_permission(&app);
            return;
        }
        notify::close_toasts(&app);
        std::thread::sleep(settle);
        if let Err(e) = capture(&app, action) {
            gui::report_error(&app, &format!("{e:#}"));
        }
    });
}

/// 평소의 아이콘. 맥은 메뉴 막대의 밝기에 맞춰 칠해지는 모양만, 윈도우와 우분투는 밝고 어두운 작업 표시줄에서
/// 모두 보이도록 색이 있는 앱 아이콘을 쓴다.
const TRAY_ICON: &[u8] = if cfg!(any(windows, target_os = "linux")) {
    include_bytes!("../icons/tray-windows.png")
} else {
    include_bytes!("../icons/tray.png")
};

/// 살아 있는 동안 캡처 중이며, 버리면 [`CAPTURING`]을 푼다.
struct Busy;

impl Drop for Busy {
    fn drop(&mut self) {
        CAPTURING.store(false, Ordering::SeqCst);
    }
}

/// 화면 녹화 권한이 없는 이유와 해결 방법을 알리고, 원하면 시스템 설정을 연다.
fn ask_screen_permission(app: &AppHandle) {
    let answer = notify::ask(
        app,
        "화면 녹화 권한이 필요합니다".to_owned(),
        "시스템 설정에서 K캡처의 화면 녹화를 허용한 뒤 K캡처를 다시 켜 주세요.".to_owned(),
        &["시스템 설정 열기", "취소"],
    );
    if answer.recv().ok().flatten() == Some(0)
        && let Err(e) = kcapture_platform::open_permission_settings(Permission::ScreenCapture)
    {
        notify::show_message(app, "시스템 설정을 열지 못했습니다", &e.to_string());
    }
}

fn capture(app: &AppHandle, action: Action) -> anyhow::Result<()> {
    let options = ShotOptions::default();
    match action {
        Action::Region => select::open(app, options, StartMode::Region, Purpose::Shot),
        Action::FixedSize => select::open(app, options, StartMode::Fixed, Purpose::Shot),
        Action::FullScreen => {
            let capturer = system_capturer();
            match capturer.monitors()?.as_slice() {
                [only] => {
                    let settings = Settings::load(&default_config_path()?)?;
                    let frame = capturer.grab(&CaptureTarget::Monitor { id: only.id })?;
                    notify::deliver(app, frame, settings, options, Some(*only));
                    Ok(())
                }
                _ => select::open(app, options, StartMode::Full, Purpose::Shot),
            }
        }
        Action::Scroll => select::open(app, options, StartMode::Region, Purpose::Scroll),
        Action::Record => select::open(app, options, StartMode::Region, Purpose::Record),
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
        let item = |accelerator: Option<&str>| MenuItem::with_id(app, id, text, true, accelerator);
        // 단축키 표기가 잘못돼도 메뉴는 보여 준다. 잘못된 값은 등록할 때 알린다.
        let item = item(action.hotkey(keys)).or_else(|_| item(None))?;
        menu.append(&item)?;
    }
    Ok(menu)
}

/// 녹화 중 메뉴의 글. 시간이 바뀌어도 열린 메뉴가 닫히지 않도록 글만 고친다.
struct RecordingMenu {
    title: MenuItem<tauri::Wry>,
    /// 녹화를 시작하기 전에는 없다.
    pause: Option<MenuItem<tauri::Wry>>,
    /// 녹화를 시작하기 전의 "녹화 시작".
    start: Option<MenuItem<tauri::Wry>>,
}

/// 녹화 중이면 그 메뉴를 담는다.
#[derive(Default)]
pub struct RecordingTray(Mutex<Option<RecordingMenu>>);

/// 시간 표시. 한 시간이 넘으면 시를 붙인다.
fn clock(seconds: u64) -> String {
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes:02}:{seconds:02}")
    }
}

fn build_recording_menu(
    app: &AppHandle,
    keys: &HotkeySettings,
    waiting: bool,
) -> tauri::Result<(Menu<tauri::Wry>, RecordingMenu)> {
    let menu = Menu::new(app)?;
    let item = |id: &str, text: &str, enabled: bool, key: Option<&str>| {
        MenuItem::with_id(app, id, text, enabled, key)
            .or_else(|_| MenuItem::with_id(app, id, text, enabled, None::<&str>))
    };
    let title = item("recording", "● 녹화 중", false, None)?;
    menu.append(&title)?;
    let mut start = None;
    let pause = if waiting {
        let begin = item("record", "● 녹화 시작", true, Some(&keys.record))?;
        menu.append(&begin)?;
        menu.append(&item(CANCEL_ID, "녹화 취소", true, None)?)?;
        start = Some(begin);
        None
    } else {
        let pause = item("pause", "일시정지", true, Some(&keys.pause_record))?;
        menu.append(&pause)?;
        let stop = item("record", "■ 정지하고 저장", true, Some(&keys.record))?;
        menu.append(&stop)?;
        Some(pause)
    };
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    for (id, text) in [
        ("region", "영역 선택 캡처"),
        ("full", "전체 화면 캡처"),
        ("scroll", "스크롤 캡처"),
    ] {
        menu.append(&item(id, text, false, None)?)?;
    }
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    menu.append(&item(
        "library",
        "캡처 목록 열기…",
        true,
        Some(&keys.open_library),
    )?)?;
    menu.append(&item("settings", "설정…", true, Some("CmdOrCtrl+,"))?)?;
    menu.append(&item("quit", "K캡처 종료", true, None)?)?;
    Ok((
        menu,
        RecordingMenu {
            title,
            pause,
            start,
        },
    ))
}

fn current_keys() -> HotkeySettings {
    default_config_path()
        .and_then(|p| Settings::load(&p))
        .map(|s| s.hotkeys)
        .unwrap_or_default()
}

/// 지금 상태(평소 또는 녹화 중)에 맞는 메뉴를 단다.
fn set_menu(app: &AppHandle, keys: &HotkeySettings) -> tauri::Result<()> {
    let Some(tray) = app.tray_by_id("main") else {
        return Ok(());
    };
    let recording = if let Some(progress) = record_window::progress(app) {
        let waiting = matches!(progress.phase, Phase::Waiting | Phase::Countdown);
        let (menu, parts) = build_recording_menu(app, keys, waiting)?;
        tray.set_menu(Some(menu))?;
        Some(parts)
    } else {
        tray.set_menu(Some(build_menu(app, keys)?))?;
        None
    };
    if let Some(state) = app.try_state::<RecordingTray>() {
        *state.0.lock().unwrap_or_else(PoisonError::into_inner) = recording;
    }
    Ok(())
}

/// 녹화 상태에 맞춰 메뉴 막대의 아이콘, 시간, 메뉴를 바꾼다.
pub fn show_recording(app: &AppHandle) {
    let handle = app.clone();
    // 메뉴 막대는 화면 조작 스레드에서 고친다.
    let result = app.run_on_main_thread(move || {
        if let Err(e) = update_recording(&handle) {
            eprintln!("메뉴 막대를 고치지 못했습니다: {e}");
        }
    });
    if let Err(e) = result {
        eprintln!("메뉴 막대를 고치지 못했습니다: {e}");
    }
}

fn update_recording(app: &AppHandle) -> tauri::Result<()> {
    let Some(tray) = app.tray_by_id("main") else {
        return Ok(());
    };
    let progress = record_window::progress(app);
    // 지금 달린 메뉴: 평소면 `None`, 녹화 메뉴면 일시정지 줄이 있는지(녹화를 시작했는지).
    let shown = app.try_state::<RecordingTray>().and_then(|s| {
        s.0.lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .map(|m| m.pause.is_some())
    });
    let started = progress.map(|p| matches!(p.phase, Phase::Recording | Phase::Saving));
    // 단계가 바뀔 때만 아이콘과 메뉴를 갈아 끼운다. 빨간 아이콘은 녹화를 시작한 뒤에만 쓴다.
    if shown != started {
        let (icon, template) = if started == Some(true) {
            (include_bytes!("../icons/tray-record.png").as_slice(), false)
        } else {
            (TRAY_ICON, true)
        };
        tray.set_icon(Some(Image::from_bytes(icon)?))?;
        tray.set_icon_as_template(template)?;
        set_menu(app, &current_keys())?;
    }
    // 메뉴 막대에는 남은 수나 녹화 시간을 보여 준다. 윈도우는 아이콘 옆에 글을 둘 수 없어
    // 마우스를 올리면 보이게 한다.
    let time = progress.and_then(|p| match p.phase {
        Phase::Waiting => None,
        Phase::Countdown => Some(p.count.to_string()),
        Phase::Recording | Phase::Saving => Some(clock(p.seconds)),
    });
    tray.set_title(Some(time.as_deref().unwrap_or("")))?;
    #[cfg(windows)]
    tray.set_tooltip(Some(match &time {
        Some(time) => format!("K캡처 {time}"),
        None => "K캡처".to_owned(),
    }))?;
    if let (Some(progress), Some(state)) = (progress, app.try_state::<RecordingTray>())
        && let Some(menu) = state
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
    {
        let title = match progress.phase {
            Phase::Waiting => "녹화 준비됨".to_owned(),
            Phase::Countdown => format!("{}초 뒤 녹화합니다", progress.count),
            Phase::Saving => "저장하는 중…".to_owned(),
            Phase::Recording if progress.paused => {
                format!("❚❚ 일시정지 {}", clock(progress.seconds))
            }
            Phase::Recording => format!("● 녹화 중 {}", clock(progress.seconds)),
        };
        menu.title.set_text(title)?;
        if let Some(start) = &menu.start {
            start.set_enabled(progress.phase == Phase::Waiting)?;
        }
        if let Some(pause) = &menu.pause {
            pause.set_text(if progress.paused {
                "계속 녹화"
            } else {
                "일시정지"
            })?;
            pause.set_enabled(progress.phase == Phase::Recording)?;
        }
    }
    Ok(())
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
    let listed = MENU
        .into_iter()
        .flatten()
        .map(|(action, _, text)| (action, text));
    for (action, text) in listed.chain(HIDDEN_KEYS) {
        if !action.is_global() {
            continue;
        }
        let Some(key) = action.hotkey(keys) else {
            continue;
        };
        let result = app
            .global_shortcut()
            .on_shortcut(key, move |app, _, event| {
                if event.state() == ShortcutState::Pressed {
                    perform(app, action, SETTLE);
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
    if app.tray_by_id("main").is_none() {
        return;
    }
    register_hotkeys(app, keys);
    if let Err(e) = set_menu(app, keys) {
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
    let icon = Image::from_bytes(TRAY_ICON).context("메뉴 막대 아이콘을 읽지 못했습니다")?;
    TrayIconBuilder::with_id("main")
        .icon(icon)
        .icon_as_template(true)
        .tooltip("K캡처")
        .menu(&build_menu(app.handle(), &settings.hotkeys)?)
        .on_menu_event(|app, event| {
            if event.id() == CANCEL_ID {
                record_window::send(app, RecordCommand::Stop);
                return;
            }
            let action = MENU
                .into_iter()
                .flatten()
                .find(|(_, id, _)| event.id() == id)
                .map(|(action, ..)| action)
                .or_else(|| (event.id() == "pause").then_some(Action::Pause));
            if let Some(action) = action {
                perform(app, action, MENU_SETTLE);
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
            "다른 프로그램이 쓰고 있거나 잘못된 단축키입니다: {}. {}에서는 계속 쓸 수 있습니다.",
            failed.join(", "),
            kcapture_platform::TRAY_NAME
        );
        notify::show_message(&handle, "일부 단축키를 등록하지 못했습니다", &message);
    }
    // 컴퓨터를 끄거나 로그아웃할 때 녹화 중이면 먼저 묻는다.
    let asked = handle.clone();
    if !kcapture_platform::guard_quit(Box::new(move |system| {
        record_window::allow_system_quit(&asked, system)
    })) {
        eprintln!("종료 확인을 준비하지 못했습니다");
    }
    // 지난번에 끝내지 못한 녹화가 있으면 되살릴지 묻는다.
    let recovering = handle.clone();
    std::thread::spawn(move || {
        std::thread::sleep(RECOVERY_DELAY);
        record_recovery::offer(&recovering);
    });
    println!("K캡처가 실행 중입니다({})", kcapture_platform::TRAY_NAME);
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
            .map(|(action, ..)| action)
            .chain(HIDDEN_KEYS.map(|(action, _)| action))
            .filter(|action| action.is_global())
            .map(|action| Shortcut::from_str(action.hotkey(&keys).unwrap()).unwrap())
            .collect();
        assert_eq!(parsed.len(), 7);
        assert!(Action::Library.is_global() && !Action::Settings.is_global());
        for (i, a) in parsed.iter().enumerate() {
            assert!(parsed[i + 1..].iter().all(|b| b != a));
        }
    }

    #[test]
    fn recording_time_shows_hours_only_when_needed() {
        assert_eq!(clock(5), "00:05");
        assert_eq!(clock(754), "12:34");
        assert_eq!(clock(3_725), "1:02:05");
    }
}
