//! K캡처 실행 파일. 인자 없이 실행하면 메뉴 막대 앱, 인자가 있으면 명령줄 도구다.

// 배포용 윈도우 실행 파일은 켤 때 검은 명령 창을 띄우지 않는다.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod cli;
mod gui;
mod library_window;
mod notify;
mod onboarding;
mod overlay_window;
mod record_adjust;
mod record_live;
mod record_pointer;
mod record_recovery;
mod record_safety;
mod record_sound;
mod record_window;
mod scroll_session;
mod scroll_window;
mod select;
mod settings_window;
mod shot;
mod tray;

use std::process::ExitCode;

fn main() -> ExitCode {
    // 명령을 붙여 부른 경우에만 결과를 그 명령 창에 보여 준다.
    if std::env::args_os().len() > 1 {
        kcapture_platform::attach_parent_console();
    }
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e:#}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> anyhow::Result<()> {
    let command = cli::parse(std::env::args_os().skip(1))?;
    shot::execute(command)
}
