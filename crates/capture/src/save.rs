use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::PngEncoder;
use image::{ExtendedColorType, ImageEncoder};
use kcapture_core::file_name::numbered_file_name;
use kcapture_core::settings::ImageFormat;
use kcapture_core::{Frame, PixelFormat};

/// 같은 이름이 있을 때 시도하는 최대 번호.
const MAX_NUMBER: u32 = 9999;

/// 이미지 저장 오류.
#[derive(Debug, thiserror::Error)]
pub enum SaveError {
    /// 이미지 형식 변환 실패.
    #[error("이미지를 저장 형식으로 바꾸지 못했습니다: {0}")]
    Encode(#[from] image::ImageError),
    /// 파일 쓰기 실패.
    #[error("저장하지 못했습니다. 폴더의 쓰기 권한과 남은 공간을 확인하세요: {path}: {source}")]
    Io {
        /// 대상 경로.
        path: PathBuf,
        /// 원인.
        source: io::Error,
    },
    /// 쓸 수 있는 파일 이름이 없다.
    #[error("같은 이름의 파일이 너무 많습니다. 저장 폴더를 정리하세요: {0}")]
    NoFreeName(PathBuf),
}

/// 프레임을 `dir`에 새 파일로 저장하고 경로를 돌려준다.
///
/// 폴더가 없으면 만든다. 기존 파일은 덮어쓰지 않고 `_2`부터 번호를 붙인다.
pub fn save_new(
    frame: &Frame,
    dir: &Path,
    stem: &str,
    format: ImageFormat,
    jpeg_quality: u8,
) -> Result<PathBuf, SaveError> {
    let bytes = encode(frame, format, jpeg_quality)?;
    let extension = match format {
        ImageFormat::Png => "png",
        ImageFormat::Jpeg => "jpg",
    };
    let io_error = |path: &Path, source| SaveError::Io {
        path: path.to_owned(),
        source,
    };
    fs::create_dir_all(dir).map_err(|e| io_error(dir, e))?;
    for number in 1..=MAX_NUMBER {
        let path = dir.join(numbered_file_name(stem, number, extension));
        let mut file = match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => file,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(io_error(&path, e)),
        };
        if let Err(e) = file.write_all(&bytes).and_then(|()| file.sync_all()) {
            drop(file);
            // 방금 만든 반쪽 파일만 지운다. 지우기에 실패해도 원래 원인을 알린다.
            let _ = fs::remove_file(&path);
            return Err(io_error(&path, e));
        }
        return Ok(path);
    }
    Err(SaveError::NoFreeName(dir.to_owned()))
}

/// 화면에 띄우기 위한 BMP(압축하지 않는 이미지 형식) 데이터를 만든다. 빠르게 만들 수 있다.
pub fn to_bmp(frame: &Frame) -> Result<Vec<u8>, SaveError> {
    const HEADER: u32 = 14 + 40;
    let too_big = || {
        SaveError::Encode(image::ImageError::Limits(
            image::error::LimitError::from_kind(image::error::LimitErrorKind::DimensionError),
        ))
    };
    let pixels = match frame.format() {
        PixelFormat::Bgra8 => frame.data(),
    };
    let total = u32::try_from(pixels.len())
        .ok()
        .and_then(|n| n.checked_add(HEADER))
        .ok_or_else(too_big)?;
    let width = i32::try_from(frame.width()).map_err(|_| too_big())?;
    let height = i32::try_from(frame.height()).map_err(|_| too_big())?;
    let mut out = Vec::with_capacity(total as usize);
    out.extend_from_slice(b"BM");
    for value in [total, 0, HEADER, 40] {
        out.extend_from_slice(&value.to_le_bytes());
    }
    out.extend_from_slice(&width.to_le_bytes());
    // 높이가 음수면 위에서 아래 순서의 데이터다.
    out.extend_from_slice(&(-height).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.resize(HEADER as usize, 0);
    out.extend_from_slice(pixels);
    Ok(out)
}

fn encode(frame: &Frame, format: ImageFormat, jpeg_quality: u8) -> Result<Vec<u8>, SaveError> {
    // 화면은 불투명하므로 투명도를 빼고 RGB로 저장한다.
    let rgb: Vec<u8> = match frame.format() {
        PixelFormat::Bgra8 => frame
            .data()
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| [p[2], p[1], p[0]])
            .collect(),
    };
    let (w, h) = (frame.width(), frame.height());
    let mut out = Vec::new();
    match format {
        ImageFormat::Png => {
            PngEncoder::new(&mut out).write_image(&rgb, w, h, ExtendedColorType::Rgb8)?;
        }
        ImageFormat::Jpeg => JpegEncoder::new_with_quality(&mut out, jpeg_quality).write_image(
            &rgb,
            w,
            h,
            ExtendedColorType::Rgb8,
        )?,
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn saves_with_numbers_and_keeps_colors_and_size() {
        let dir = std::env::temp_dir().join(format!("KCapture-save-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        // BGRA: 파랑 10, 초록 20, 빨강 30.
        let data = [10, 20, 30, 255].repeat(6);
        let frame = Frame::new(3, 2, PixelFormat::Bgra8, Duration::ZERO, data).unwrap();

        let first = save_new(&frame, &dir, "a", ImageFormat::Png, 90).unwrap();
        let original = fs::read(&first).unwrap();
        let second = save_new(&frame, &dir, "a", ImageFormat::Png, 90).unwrap();
        assert_eq!(first, dir.join("a.png"));
        assert_eq!(second, dir.join("a_2.png"));
        assert_eq!(fs::read(&first).unwrap(), original);

        let png = image::open(&first).unwrap().to_rgb8();
        assert_eq!(png.dimensions(), (3, 2));
        assert_eq!(png.get_pixel(2, 1).0, [30, 20, 10]);

        let jpeg = save_new(&frame, &dir, "a", ImageFormat::Jpeg, 90).unwrap();
        assert_eq!(jpeg, dir.join("a.jpg"));
        assert_eq!(image::open(&jpeg).unwrap().to_rgb8().dimensions(), (3, 2));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn bmp_has_header_size_and_pixels() {
        let data = [10, 20, 30, 255].repeat(6);
        let frame = Frame::new(3, 2, PixelFormat::Bgra8, Duration::ZERO, data.clone()).unwrap();
        let bmp = to_bmp(&frame).unwrap();
        assert_eq!(&bmp[..2], b"BM");
        assert_eq!(bmp.len(), 54 + data.len());
        assert_eq!(bmp[18..22], 3i32.to_le_bytes());
        assert_eq!(bmp[22..26], (-2i32).to_le_bytes());
        assert_eq!(bmp[54..], data);
    }

    #[test]
    fn unwritable_folder_is_an_error() {
        let file = std::env::temp_dir().join(format!("KCapture-notdir-{}", std::process::id()));
        fs::write(&file, b"x").unwrap();
        let frame = Frame::new(1, 1, PixelFormat::Bgra8, Duration::ZERO, vec![0; 4]).unwrap();
        let result = save_new(&frame, &file, "a", ImageFormat::Png, 90);
        fs::remove_file(&file).unwrap();
        assert!(matches!(result, Err(SaveError::Io { .. })));
    }
}
