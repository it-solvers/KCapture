//! 오류 기록 파일. 터미널 없이 켠 앱의 오류 글을 이 컴퓨터의 파일에 남긴다.
//!
//! 화면이나 소리의 내용은 남기지 않으며 어디에도 보내지 않는다.

#[cfg(unix)]
use std::fs::OpenOptions;
use std::io;
use std::path::{Path, PathBuf};

/// 기록이 이 크기를 넘으면 앞의 것으로 옮기고 새로 쓴다.
#[cfg(unix)]
const LIMIT: u64 = 1024 * 1024;

/// 오류 기록 파일의 위치. 알 수 없는 운영체제나 환경에서는 `None`이다.
pub fn log_path() -> Option<PathBuf> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let home = std::env::var_os("HOME")?;
    Some(PathBuf::from(home).join("Library/Logs/KCapture/kcapture.log"))
}

/// `path`를 이어 쓰기로 연다. 너무 크면 이름 끝에 `.old`를 붙여 하나만 남기고 새로 만든다.
#[cfg(unix)]
fn open_log(path: &Path) -> io::Result<std::fs::File> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    if std::fs::metadata(path).is_ok_and(|m| m.len() > LIMIT) {
        std::fs::rename(path, path.with_extension("log.old"))?;
    }
    OpenOptions::new().create(true).append(true).open(path)
}

/// 표준 오류가 터미널이 아니면 `path`의 파일로 보낸다. 보냈으면 참이다.
///
/// 이후의 오류 글과 비정상 종료 이유가 모두 파일에 남는다. 프로그램을 시작할 때 한 번 부른다.
#[cfg(unix)]
pub fn keep_errors_in(path: &Path) -> io::Result<bool> {
    use std::io::IsTerminal;
    use std::os::fd::AsRawFd;

    if io::stderr().is_terminal() {
        return Ok(false);
    }
    let file = open_log(path)?;
    // SAFETY: 열려 있는 파일 번호를 표준 오류 번호에 복제한다. 원래 파일은 닫혀도 복제본은 남는다.
    if unsafe { libc::dup2(file.as_raw_fd(), libc::STDERR_FILENO) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(true)
}

/// 이 운영체제에서는 아직 남기지 않는다.
#[cfg(not(unix))]
pub fn keep_errors_in(_path: &Path) -> io::Result<bool> {
    Ok(false)
}

#[cfg(all(test, unix))]
mod tests {
    use std::io::Write;

    use super::*;

    #[test]
    fn appends_and_keeps_only_one_old_log() {
        let folder = std::env::temp_dir().join(format!("kcapture-log-{}", std::process::id()));
        let path = folder.join("안/kcapture.log");
        for text in ["a", "b"] {
            assert!(open_log(&path).is_ok_and(|mut f| f.write_all(text.as_bytes()).is_ok()));
        }
        assert_eq!(std::fs::read_to_string(&path).ok().as_deref(), Some("ab"));
        let big = vec![b'x'; LIMIT as usize + 1];
        assert!(std::fs::write(&path, big).is_ok());
        assert!(open_log(&path).is_ok());
        assert_eq!(std::fs::metadata(&path).map(|m| m.len()).ok(), Some(0));
        assert!(path.with_extension("log.old").exists());
        let _ = std::fs::remove_dir_all(&folder);
    }
}
