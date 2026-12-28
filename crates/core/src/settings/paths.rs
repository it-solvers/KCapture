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
    Ok(config_root()?.join("KCapture").join("config.toml"))
}

/// 기본 저장 폴더(사용자의 그림 폴더 안의 `K캡처`).
pub fn default_save_dir() -> Result<PathBuf, SettingsError> {
    Ok(pictures_dir(env_dir(HOME_VAR)?).join("K캡처"))
}

#[cfg(not(target_os = "linux"))]
fn pictures_dir(home: PathBuf) -> PathBuf {
    home.join("Pictures")
}

/// 리눅스는 언어에 따라 그림 폴더의 이름이 다르다(한국어 우분투는 `사진`).
#[cfg(target_os = "linux")]
fn pictures_dir(home: PathBuf) -> PathBuf {
    std::fs::read_to_string(home.join(".config/user-dirs.dirs"))
        .ok()
        .and_then(|text| {
            text.lines().find_map(|line| {
                let value = line
                    .trim()
                    .strip_prefix("XDG_PICTURES_DIR=")?
                    .trim_matches('"');
                let path = match value.strip_prefix("$HOME/") {
                    Some(rest) => home.join(rest),
                    None => PathBuf::from(value),
                };
                (path.is_absolute() && path != home).then_some(path)
            })
        })
        .unwrap_or_else(|| home.join("Pictures"))
}
