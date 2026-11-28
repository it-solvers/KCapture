//! 스크롤 캡처의 임시 파일과 저장.

use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Seek};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use anyhow::Context;
use kcapture_capture::save_rows_new;
use kcapture_core::file_name::{CaptureKind, file_stem};
use kcapture_core::settings::{Settings, default_save_dir};
use kcapture_scroll::Stitched;

use crate::cli::ShotOptions;

/// 이어 붙인 행을 담는 임시 파일. 버려지면 지운다.
pub struct TempRows(PathBuf);

impl TempRows {
    pub fn create() -> std::io::Result<(Self, File)> {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let path = std::env::temp_dir().join(format!(
            "KCapture-scroll-{}-{}.raw",
            std::process::id(),
            COUNT.fetch_add(1, Ordering::Relaxed)
        ));
        let file = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .open(&path)?;
        Ok((Self(path), file))
    }
}

impl Drop for TempRows {
    fn drop(&mut self) {
        if let Err(e) = fs::remove_file(&self.0) {
            eprintln!("임시 파일을 지우지 못했습니다: {}: {e}", self.0.display());
        }
    }
}

/// 저장한 이미지 하나.
pub struct SavedImage {
    pub path: PathBuf,
    pub width: u32,
    pub height: u32,
}

/// 이어 붙인 임시 파일을 이미지로 저장한다. `split`이 있으면 그 높이마다 나눠 여러 장으로 저장한다.
pub fn save_stitched(
    stitched: Stitched<BufWriter<File>>,
    settings: &Settings,
    options: &ShotOptions,
    split: Option<u32>,
) -> anyhow::Result<Vec<SavedImage>> {
    let mut file = stitched
        .output
        .into_inner()
        .map_err(|e| e.into_error())
        .context("임시 파일을 쓰지 못했습니다")?;
    file.rewind().context("임시 파일을 읽지 못했습니다")?;
    let mut rows = BufReader::new(file);
    let dir = match options.out.clone().or_else(|| settings.save.folder.clone()) {
        Some(dir) => dir,
        None => default_save_dir()?,
    };
    let stem = file_stem(
        &settings.save.file_name_pattern,
        CaptureKind::Scroll,
        crate::shot::now(),
    );
    pieces(stitched.height, split)
        .into_iter()
        .map(|height| {
            let path = save_rows_new(
                &mut rows,
                (stitched.width, height),
                &dir,
                &stem,
                options.format.unwrap_or(settings.save.image_format),
                settings.save.jpeg_quality,
            )?;
            Ok(SavedImage {
                path,
                width: stitched.width,
                height,
            })
        })
        .collect()
}

/// 전체 높이를 나눠 저장할 조각들의 높이.
fn pieces(total: u32, split: Option<u32>) -> Vec<u32> {
    let size = split.filter(|&s| s > 0).unwrap_or(total.max(1));
    (0..total.div_ceil(size))
        .map(|i| size.min(total - i * size))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_height_into_pieces() {
        assert_eq!(pieces(100, None), [100]);
        assert_eq!(pieces(250, Some(100)), [100, 100, 50]);
        assert_eq!(pieces(200, Some(100)), [100, 100]);
    }
}
