//! 캡처 목록(F12). 별도 저장소 없이 저장 폴더의 파일을 그대로 읽는다.

use std::path::{Path, PathBuf};
use std::time::SystemTime;
use std::{fs, io};

use crate::file_name::CaptureKind;

/// 목록의 파일 하나.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// 파일 이름(확장자 포함).
    pub name: String,
    /// 종류.
    pub kind: CaptureKind,
    /// 크기(바이트).
    pub size: u64,
    /// 마지막으로 바뀐 시각.
    pub modified: SystemTime,
}

/// 파일 작업 오류.
#[derive(Debug, thiserror::Error)]
pub enum LibraryError {
    /// 저장 폴더를 읽을 수 없다.
    #[error("저장 폴더를 읽을 수 없습니다. 폴더의 권한을 확인하세요: {path}: {source}")]
    Read {
        /// 폴더.
        path: PathBuf,
        /// 원인.
        source: io::Error,
    },
    /// 파일 이름으로 쓸 수 없다.
    #[error("파일 이름에는 / \\ : * ? \" < > | 를 쓸 수 없고, 점으로 시작할 수 없습니다")]
    BadName,
    /// 파일이 없다.
    #[error("파일을 찾을 수 없습니다. 옮겨졌거나 지워졌을 수 있습니다: {0}")]
    Missing(String),
    /// 같은 이름의 파일이 있다.
    #[error("같은 이름의 파일이 이미 있습니다: {0}")]
    Exists(String),
    /// 이름을 바꾸지 못했다.
    #[error("이름을 바꾸지 못했습니다: {0}")]
    Rename(io::Error),
}

/// 확장자와 파일명 앞부분으로 종류를 정한다. 목록에 넣지 않는 파일은 `None`이다.
pub fn kind_of(name: &str) -> Option<CaptureKind> {
    if name.starts_with('.') {
        return None;
    }
    let extension = Path::new(name).extension()?.to_str()?.to_ascii_lowercase();
    match extension.as_str() {
        "png" | "jpg" | "jpeg" => Some(if name.starts_with(CaptureKind::Scroll.label()) {
            CaptureKind::Scroll
        } else {
            CaptureKind::Screenshot
        }),
        "mp4" => Some(CaptureKind::Recording),
        _ => None,
    }
}

/// 폴더의 캡처 파일을 새것부터 돌려준다. 폴더가 아직 없으면 빈 목록이다.
pub fn scan(folder: &Path) -> Result<Vec<Entry>, LibraryError> {
    let read_error = |source| LibraryError::Read {
        path: folder.to_owned(),
        source,
    };
    let files = match fs::read_dir(folder) {
        Ok(files) => files,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(read_error(e)),
    };
    let mut entries = Vec::new();
    for file in files {
        let file = file.map_err(read_error)?;
        // 이름이 글자로 바뀌지 않는 파일과 읽는 사이에 사라진 파일은 건너뛴다.
        let Ok(name) = file.file_name().into_string() else {
            continue;
        };
        let Some(kind) = kind_of(&name) else {
            continue;
        };
        let Ok(meta) = file.metadata() else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        entries.push(Entry {
            name,
            kind,
            size: meta.len(),
            modified: meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
        });
    }
    entries.sort_by(|a, b| {
        b.modified
            .cmp(&a.modified)
            .then_with(|| b.name.cmp(&a.name))
    });
    Ok(entries)
}

/// 이름이 폴더 바로 아래의 파일 하나를 가리키는지 확인한다.
fn is_plain_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && !name.chars().any(|c| {
            c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
        })
}

/// 저장 폴더 안의 캡처 파일 경로. 폴더 밖을 가리키는 이름이나 없는 파일은 오류다.
pub fn file_path(folder: &Path, name: &str) -> Result<PathBuf, LibraryError> {
    if !is_plain_name(name) || kind_of(name).is_none() {
        return Err(LibraryError::BadName);
    }
    let path = folder.join(name);
    match fs::symlink_metadata(&path) {
        Ok(meta) if meta.is_file() => Ok(path),
        _ => Err(LibraryError::Missing(name.to_owned())),
    }
}

/// 파일 이름을 바꾸고 새 이름을 돌려준다. 확장자는 유지하며 다른 파일을 덮어쓰지 않는다.
///
/// `new_name`에 확장자가 없으면 원래 확장자를 붙인다.
pub fn rename(folder: &Path, name: &str, new_name: &str) -> Result<String, LibraryError> {
    let from = file_path(folder, name)?;
    let extension = from
        .extension()
        .and_then(|e| e.to_str())
        .ok_or(LibraryError::BadName)?;
    let new_name = new_name.trim();
    if !is_plain_name(new_name) {
        return Err(LibraryError::BadName);
    }
    let keeps_extension = Path::new(new_name)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case(extension));
    let new_name = if keeps_extension {
        new_name.to_owned()
    } else {
        format!("{new_name}.{extension}")
    };
    if new_name == name {
        return Ok(new_name);
    }
    let to = folder.join(&new_name);
    // 대소문자만 바꾸는 경우는 같은 파일이다.
    let only_case = new_name.to_lowercase() == name.to_lowercase();
    if !only_case && fs::symlink_metadata(&to).is_ok() {
        return Err(LibraryError::Exists(new_name));
    }
    fs::rename(&from, &to).map_err(LibraryError::Rename)?;
    Ok(new_name)
}

#[cfg(test)]
mod tests;
