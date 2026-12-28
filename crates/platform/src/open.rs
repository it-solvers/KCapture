use std::io;
use std::path::Path;
#[cfg(any(target_os = "macos", target_os = "linux"))]
use std::process::Command;

/// 파일을 열지 못했을 때의 오류.
#[derive(Debug, thiserror::Error)]
#[error("파일을 열지 못했습니다. 파일이 옮겨지거나 지워지지 않았는지 확인하세요. 원인: {0}")]
pub struct OpenError(#[from] io::Error);

#[cfg(any(target_os = "macos", target_os = "linux"))]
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

/// 윈도우 셸(탐색기 바탕)에 `target`을 기본 방식으로 열게 한다. 크레이트 안에서만 쓴다.
#[cfg(windows)]
pub(crate) fn open_target(target: impl AsRef<std::ffi::OsStr>) -> Result<(), OpenError> {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::null;

    #[link(name = "shell32")]
    unsafe extern "system" {
        fn ShellExecuteW(
            window: *const c_void,
            operation: *const u16,
            file: *const u16,
            parameters: *const u16,
            directory: *const u16,
            show: i32,
        ) -> isize;
    }
    /// `SW_SHOWNORMAL`.
    const SHOW: i32 = 1;
    let file: Vec<u16> = target.as_ref().encode_wide().chain([0]).collect();
    // SAFETY: 0으로 끝나는 글을 넘기고, 나머지는 생략을 뜻하는 빈 포인터다.
    let result = unsafe { ShellExecuteW(null(), null(), file.as_ptr(), null(), null(), SHOW) };
    // 32 이하의 값은 실패다.
    if result > 32 {
        Ok(())
    } else {
        Err(io::Error::last_os_error().into())
    }
}

/// 컴퓨터의 기본 프로그램으로 파일을 연다.
#[cfg(windows)]
pub fn open_file(path: &Path) -> Result<(), OpenError> {
    existing(path)?;
    open_target(path)
}

/// 파일이 선택된 상태로 폴더를 연다.
#[cfg(windows)]
pub fn reveal_file(path: &Path) -> Result<(), OpenError> {
    use std::os::windows::process::CommandExt;

    existing(path)?;
    // 탐색기는 성공해도 실패 상태로 끝나므로 켰는지만 확인한다. 윈도우 파일 이름에는 따옴표가 없다.
    // 경로의 `/`는 탐색기가 알아듣지 못해 바꾼다.
    let path = path.to_string_lossy().replace('/', "\\");
    std::process::Command::new("explorer.exe")
        .raw_arg(format!("/select,\"{path}\""))
        .spawn()?;
    Ok(())
}

/// 컴퓨터의 기본 프로그램으로 파일을 연다.
#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
pub fn open_file(path: &Path) -> Result<(), OpenError> {
    existing(path)?;
    Err(io::Error::from(io::ErrorKind::Unsupported).into())
}

/// 파일이 선택된 상태로 폴더를 연다.
#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
pub fn reveal_file(path: &Path) -> Result<(), OpenError> {
    existing(path)?;
    Err(io::Error::from(io::ErrorKind::Unsupported).into())
}

/// 컴퓨터의 기본 프로그램으로 파일을 연다.
#[cfg(target_os = "linux")]
pub fn open_file(path: &Path) -> Result<(), OpenError> {
    existing(path)?;
    run(Command::new("xdg-open").arg(path))
}

/// 파일 주소(`file://`)에 쓸 수 있게 경로를 바꾼다.
#[cfg(target_os = "linux")]
fn file_uri(path: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;

    path.as_os_str()
        .as_bytes()
        .iter()
        .fold(String::from("file://"), |mut uri, &b| {
            if b.is_ascii_alphanumeric() || b"/-_.~".contains(&b) {
                uri.push(char::from(b));
            } else {
                uri.push_str(&format!("%{b:02X}"));
            }
            uri
        })
}

/// 파일이 선택된 상태로 폴더를 연다. 파일 관리자가 그 기능이 없으면 폴더만 연다.
#[cfg(target_os = "linux")]
pub fn reveal_file(path: &Path) -> Result<(), OpenError> {
    existing(path)?;
    let shown = run(Command::new("gdbus").args([
        "call",
        "--session",
        "--dest=org.freedesktop.FileManager1",
        "--object-path=/org/freedesktop/FileManager1",
        "--method=org.freedesktop.FileManager1.ShowItems",
        &format!("['{}']", file_uri(path)),
        "",
    ]));
    shown.or_else(|_| run(Command::new("xdg-open").arg(path.parent().unwrap_or(path))))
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
