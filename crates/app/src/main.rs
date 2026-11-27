//! K캡처 실행 파일. M1에서는 설정을 읽고 종료한다.

use std::process::ExitCode;

use k_capture_core::settings::{Settings, SettingsError, default_config_path};

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), SettingsError> {
    let path = default_config_path()?;
    Settings::load(&path)?;
    println!("K캡처 {}", env!("CARGO_PKG_VERSION"));
    println!("설정 파일: {}", path.display());
    Ok(())
}
