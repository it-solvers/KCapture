//! 비정상 종료로 남은 임시 녹화를 다음 실행 때 되살린다.

use std::path::{Path, PathBuf};
use std::sync::mpsc::channel;

use kcapture_core::file_name::numbered_file_name;
use kcapture_core::settings::{Settings, default_config_path, default_save_dir};
use kcapture_record::{find_ffmpeg, recover, temp_path};
use tauri::AppHandle;

use crate::shot::Stored;
use crate::{library_window, notify, record_window};

/// 되살릴지 묻는 단추. 순서가 답의 번호다.
const BUTTONS: [&str; 3] = ["복구하기", "나중에 묻기", "삭제(되돌릴 수 없음)"];

/// 폴더에 남은 임시 녹화. 빈 파일은 넣지 않는다.
fn leftovers(save_folder: &Path) -> Vec<(PathBuf, u64)> {
    // 임시 폴더의 위치는 녹화 크레이트가 정한다.
    let probe = temp_path(save_folder, "x");
    let Some(entries) = probe.parent().and_then(|f| std::fs::read_dir(f).ok()) else {
        return Vec::new();
    };
    let mut found: Vec<(PathBuf, u64)> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "mp4"))
        .filter_map(|p| {
            let size = std::fs::metadata(&p).ok()?.len();
            (size > 0).then_some((p, size))
        })
        .collect();
    found.sort();
    found
}

/// 되살린 영상을 저장할, 아직 없는 파일.
fn recovered_path(folder: &Path, temp: &Path) -> Option<PathBuf> {
    let stem = format!("{}_복구", temp.file_stem()?.to_str()?);
    (1..10_000)
        .map(|number| folder.join(numbered_file_name(&stem, number, "mp4")))
        .find(|path| !path.exists())
}

/// 메인 스레드에서 질문 창을 띄우고 답을 기다린다.
fn question(app: &AppHandle, message: String) -> Option<usize> {
    let (answer, wait) = channel();
    app.run_on_main_thread(move || {
        let chosen =
            kcapture_platform::ask("이전 녹화가 정상 종료되지 않았습니다", &message, &BUTTONS);
        // 기다리는 쪽이 없어도 된다.
        let _ = answer.send(chosen);
    })
    .ok()?;
    wait.recv().ok().flatten()
}

fn restore(app: &AppHandle, folder: &Path, temp: &Path) -> Result<(), String> {
    let ffmpeg = find_ffmpeg().map_err(|e| e.to_string())?;
    let output = recovered_path(folder, temp).ok_or("저장할 파일 이름을 정하지 못했습니다")?;
    recover(&ffmpeg, temp, &output).map_err(|e| e.to_string())?;
    library_window::changed(app);
    let duration = kcapture_core::mp4::duration(&output).unwrap_or_default();
    let stored = Stored {
        path: output,
        copied: false,
        warning: None,
    };
    notify::announce_video(app, stored, duration);
    Ok(())
}

/// 남은 임시 녹화가 있으면 하나씩 어떻게 할지 묻는다. 화면 조작 스레드가 아닌 곳에서 부른다.
pub fn offer(app: &AppHandle) {
    let folder = default_config_path()
        .and_then(|path| Settings::load(&path))
        .and_then(|s| match s.save.folder {
            Some(folder) => Ok(folder),
            None => default_save_dir(),
        });
    let Ok(folder) = folder else {
        // 설정을 읽지 못한 이유는 앱 시작 때 알린다.
        return;
    };
    for (temp, size) in leftovers(&folder) {
        // 지금 녹화 중인 파일은 건드리지 않는다.
        if record_window::is_active(app) {
            return;
        }
        let name = temp
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let message = format!(
            "{name} ({}MB)의 임시 파일이 남아 있습니다. 복구하면 영상 파일로 저장합니다.",
            (size / (1024 * 1024)).max(1)
        );
        match question(app, message) {
            Some(0) => {
                if let Err(e) = restore(app, &folder, &temp) {
                    let message = format!("{e}. 임시 파일은 남겨 두었습니다: {}", temp.display());
                    notify::show_message(app, "녹화를 복구하지 못했습니다", &message);
                }
            }
            Some(2) => {
                if let Err(e) = kcapture_record::discard(&temp) {
                    notify::show_message(app, "임시 파일을 지우지 못했습니다", &e.to_string());
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_unfinished_recordings_and_picks_a_new_name() {
        let folder = std::env::temp_dir().join(format!("kcapture-복구-{}", std::process::id()));
        let temp = temp_path(&folder, "녹화_1");
        let parent = temp.parent().map(Path::to_path_buf).unwrap_or_default();
        assert!(std::fs::create_dir_all(&parent).is_ok());
        for (path, data) in [
            (temp.clone(), "data"),
            (parent.join("빈.mp4"), ""),
            (parent.join("다른.txt"), "x"),
        ] {
            assert!(std::fs::write(path, data).is_ok());
        }
        assert_eq!(leftovers(&folder), [(temp.clone(), 4)]);
        assert_eq!(
            recovered_path(&folder, &temp),
            Some(folder.join("녹화_1_복구.mp4"))
        );
        let _ = std::fs::remove_dir_all(&folder);
        assert!(leftovers(&folder).is_empty());
    }
}
