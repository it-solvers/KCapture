//! Tauri(웹 화면 기술로 데스크톱 앱을 만드는 도구) 실행과 공통 처리.

use anyhow::Context;
use tauri::{AppHandle, Manager, RunEvent, Window, WindowEvent, http};

use crate::cli::ShotOptions;
use crate::select::{self, StartMode};
use crate::{
    library_window, notify, onboarding, record_window, scroll_window, settings_window, tray,
};

/// 앱 실행 방식.
#[derive(Debug)]
pub enum Mode {
    /// 메뉴 막대에 상주한다.
    Tray,
    /// 영역 선택을 한 번 하고 끝낸다(`select` 명령).
    Once(ShotOptions),
}

/// 상태로 보관하는 실행 방식.
pub struct Running {
    pub once: bool,
}

/// `select` 명령이면 프로그램을 끝낸다. 메뉴 막대 앱이면 아무것도 하지 않는다.
pub fn quit_if_once(app: &AppHandle, code: i32) {
    if app.try_state::<Running>().is_some_and(|r| r.once) {
        app.exit(code);
    }
}

/// 오류를 알린다. 메뉴 막대 앱은 안내 창을 띄우고, `select` 명령은 출력 후 끝낸다.
pub fn report_error(app: &AppHandle, message: &str) {
    eprintln!(
        "{} {message}",
        chrono::Local::now().format("%Y-%m-%d %H:%M:%S")
    );
    if app.try_state::<Running>().is_some_and(|r| r.once) {
        app.exit(1);
    } else {
        notify::show_message(app, "작업을 마치지 못했습니다", message);
    }
}

/// `frame://localhost/창이름` 요청에 그 창이 쓸 그림을 돌려준다. 다른 창의 그림은 주지 않는다.
fn frame_response(app: &AppHandle, requester: &str, path: &str) -> http::Response<Vec<u8>> {
    let name = path.trim_start_matches('/');
    let bmp = (name == requester)
        .then(|| select::bmp_of(app, name).or_else(|| notify::thumbnail_bmp_of(app, name)))
        .flatten();
    let (status, body) = match bmp {
        Some(body) => (http::StatusCode::OK, body),
        None => (http::StatusCode::NOT_FOUND, Vec::new()),
    };
    let mut response = http::Response::new(body);
    *response.status_mut() = status;
    response.headers_mut().insert(
        http::header::CONTENT_TYPE,
        http::HeaderValue::from_static("image/bmp"),
    );
    response
}

/// 사용자가 창을 직접 닫았을 때의 정리. 프로그램이 창을 없앨 때는 불리지 않는다.
fn on_window_event(window: &Window, event: &WindowEvent) {
    if !matches!(event, WindowEvent::CloseRequested { .. }) {
        return;
    }
    let app = window.app_handle();
    if window.label() == settings_window::LABEL {
        settings_window::closed(app);
    } else if window.label().starts_with("selector-") {
        select::cancel(app.clone());
    } else if window.label().starts_with("notice-") {
        quit_if_once(app, 1);
    }
}

/// Finder에서 켠 앱의 오류 글을 파일에 남기고, 언제 어느 버전을 켰는지 적는다.
fn keep_log() {
    let Some(path) = kcapture_platform::log_path() else {
        return;
    };
    match kcapture_platform::keep_errors_in(&path) {
        Ok(true) => eprintln!(
            "== {} K캡처 {} 시작",
            chrono::Local::now().format("%Y-%m-%d %H:%M:%S"),
            env!("CARGO_PKG_VERSION")
        ),
        Ok(false) => {}
        Err(e) => eprintln!("오류 기록 파일을 열지 못했습니다: {e}"),
    }
}

/// 앱을 실행한다.
pub fn run(mode: Mode) -> anyhow::Result<()> {
    let once = !matches!(mode, Mode::Tray);
    // 상주 앱이 두 개면 아이콘이 겹치고 단축키가 등록되지 않는다.
    let _instance = if once {
        None
    } else {
        let Some(instance) = kcapture_platform::single_instance() else {
            kcapture_platform::ask(
                "K캡처가 이미 실행 중입니다",
                "작업 표시줄 오른쪽의 K캡처 아이콘을 누르세요. 보이지 않으면 ^ 안에 있습니다.",
                &["확인"],
            );
            return Ok(());
        };
        Some(instance)
    };
    if !once {
        keep_log();
    }
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .manage(Running { once })
        .manage(select::Selecting::default())
        .manage(notify::Notices::default())
        .manage(tray::FailedHotkeys::default())
        .manage(tray::RecordingTray::default())
        .manage(scroll_window::Scrolling::default())
        .manage(record_window::Recording::default())
        .register_uri_scheme_protocol("frame", |context, request| {
            frame_response(
                context.app_handle(),
                context.webview_label(),
                request.uri().path(),
            )
        })
        .invoke_handler(tauri::generate_handler![
            select::init,
            select::ready,
            select::fail,
            select::focus,
            select::pointer,
            select::nudge,
            select::set_mode,
            select::save_preset,
            select::confirm,
            select::confirm_record,
            record_window::record_view,
            record_window::record_start_key,
            record_window::record_region,
            record_window::record_drawn,
            record_window::record_command,
            record_window::record_cursor,
            record_window::record_size,
            record_window::record_size_view,
            record_window::record_set_size,
            record_window::record_save_preset,
            record_window::record_panel_fit,
            library_window::library_record,
            scroll_window::scroll_view,
            scroll_window::scroll_drawn,
            scroll_window::scroll_command,
            select::capture_monitor,
            select::cancel,
            notify::toast_info,
            notify::notice_info,
            notify::retry_save,
            notify::save_elsewhere,
            notify::copy_failed,
            notify::reveal_unsaved,
            notify::close_window,
            settings_window::settings_view,
            settings_window::settings_change,
            settings_window::settings_pick_folder,
            settings_window::settings_licenses,
            settings_window::settings_capture_key,
            library_window::library_list,
            library_window::library_open,
            library_window::library_reveal,
            library_window::library_copy,
            library_window::library_rename,
            library_window::library_trash,
            library_window::library_capture,
            onboarding::welcome_view,
            onboarding::onboarding_go,
            onboarding::permission_open,
            onboarding::app_restart,
            onboarding::tour_view,
            onboarding::tour_replay
        ])
        .on_window_event(on_window_event)
        .setup(move |app| {
            match mode {
                Mode::Tray => tray::setup(app)?,
                Mode::Once(options) => {
                    let handle = app.handle().clone();
                    std::thread::spawn(move || {
                        if let Err(e) =
                            select::open(&handle, options, StartMode::Region, select::Purpose::Shot)
                        {
                            report_error(&handle, &format!("{e:#}"));
                        }
                    });
                }
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .context("앱을 시작하지 못했습니다")?
        .run(move |_app, event| {
            // 창이 모두 닫혀도 메뉴 막대 앱은 계속 실행한다.
            if let RunEvent::ExitRequested {
                code: None, api, ..
            } = event
            {
                api.prevent_exit();
            }
        });
    Ok(())
}
