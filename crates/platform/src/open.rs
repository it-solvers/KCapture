use std::io;
use std::path::Path;
#[cfg(target_os = "macos")]
use std::process::Command;

/// 파일을 열지 못했을 때의 오류.
#[derive(Debug, thiserror::Error)]
#[error("파일을 열지 못했습니다. 파일이 옮겨지거나 지워지지 않았는지 확인하세요. 원인: {0}")]
pub struct OpenError(#[from] io::Error);

#[cfg(target_os = "macos")]
fn run(command: &mut Command) -> Result<(), OpenError> {
    let status = command.status()?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!("종료 상태 {status}")).into())
    }
}

/// 주소(시스템 설정 화면 등)를 기본 프로그램으로 연다. 크레이트 안에서만 쓴다.
#[cfg(target_os = "macos")]
pub(crate) fn open_target(target: &str) -> Result<(), OpenError> {
    run(Command::new("/usr/bin/open").arg(target))
}

fn existing(path: &Path) -> Result<(), OpenError> {
    if path.exists() {
        Ok(())
    } else {
        Err(io::Error::from(io::ErrorKind::NotFound).into())
    }
}

/// 컴퓨터의 기본 프로그램으로 파일을 연다.
#[cfg(target_os = "macos")]
pub fn open_file(path: &Path) -> Result<(), OpenError> {
    existing(path)?;
    run(Command::new("/usr/bin/open").arg(path))
}

/// 파일이 선택된 상태로 폴더를 연다.
#[cfg(target_os = "macos")]
pub fn reveal_file(path: &Path) -> Result<(), OpenError> {
    existing(path)?;
    run(Command::new("/usr/bin/open").arg("-R").arg(path))
}

/// 컴퓨터의 기본 프로그램으로 파일을 연다.
#[cfg(not(target_os = "macos"))]
pub fn open_file(path: &Path) -> Result<(), OpenError> {
    existing(path)?;
    Err(io::Error::from(io::ErrorKind::Unsupported).into())
}

/// 파일이 선택된 상태로 폴더를 연다.
#[cfg(not(target_os = "macos"))]
pub fn reveal_file(path: &Path) -> Result<(), OpenError> {
    existing(path)?;
    Err(io::Error::from(io::ErrorKind::Unsupported).into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_file_is_an_error() {
        let path = Path::new("/KCapture-없는-파일");
        assert!(open_file(path).is_err());
        assert!(reveal_file(path).is_err());
    }
}
