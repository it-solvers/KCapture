use std::path::PathBuf;

use super::SettingsError;

#[cfg(target_os = "windows")]
const HOME_VAR: &str = "USERPROFILE";
#[cfg(not(target_os = "windows"))]
const HOME_VAR: &str = "HOME";

fn env_dir(name: &'static str) -> Result<PathBuf, SettingsError> {
    std::env::var_os(name)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or(SettingsError::NoUserDir(name))
}

#[cfg(target_os = "macos")]
fn config_root() -> Result<PathBuf, SettingsError> {
    Ok(env_dir(HOME_VAR)?.join("Library/Application Support"))
}

#[cfg(target_os = "windows")]
fn config_root() -> Result<PathBuf, SettingsError> {
    env_dir("APPDATA")
}

// 지원 대상은 macOS와 Windows다. 다른 환경에서도 빌드와 테스트는 되도록 둔다.
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn config_root() -> Result<PathBuf, SettingsError> {
    Ok(env_dir(HOME_VAR)?.join(".config"))
}

/// 설정 파일의 기본 경로.
pub fn default_config_path() -> Result<PathBuf, SettingsError> {
    Ok(config_root()?.join("k-capture").join("config.toml"))
}

/// 기본 저장 폴더(사용자 폴더의 `Pictures/K캡처`).
pub fn default_save_dir() -> Result<PathBuf, SettingsError> {
    Ok(env_dir(HOME_VAR)?.join("Pictures").join("K캡처"))
}
