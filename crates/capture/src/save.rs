use std::fs::{self, File, OpenOptions};
use std::io::{self, BufWriter, Read, Write};
use std::path::{Path, PathBuf};

use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::PngEncoder;
use image::{ExtendedColorType, ImageEncoder};
use kcapture_core::file_name::candidate_file_name;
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
    /// 긴 PNG 변환 실패.
    #[error("PNG로 바꾸지 못했습니다: {0}")]
    Png(String),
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
/// 폴더가 없으면 만든다. 기존 파일은 덮어쓰지 않고 이름의 시각을 1초씩 뒤로 민다.
pub fn save_new(
    frame: &Frame,
    dir: &Path,
    stem: &str,
    format: ImageFormat,
    jpeg_quality: u8,
) -> Result<PathBuf, SaveError> {
    let bytes = encode(frame, format, jpeg_quality)?;
    write_new(dir, stem, format, |out| Ok(out.write_all(&bytes)))
}

/// `rows`에서 읽은 BGRA 행들을 `width`×`height` 이미지의 새 파일로 저장한다.
///
/// PNG는 한 줄씩 바로 써서 긴 이미지도 메모리를 적게 쓴다. JPEG는 전체를 메모리에 올린다.
/// 파일 이름 규칙과 덮어쓰지 않는 것은 [`save_new`]와 같다.
pub fn save_rows_new(
    rows: &mut impl Read,
    size: (u32, u32),
    dir: &Path,
    stem: &str,
    format: ImageFormat,
    jpeg_quality: u8,
) -> Result<PathBuf, SaveError> {
    let (width, height) = size;
    let mut row = vec![0; width as usize * 4];
    let mut rgb = Vec::with_capacity(width as usize * 3);
    match format {
        ImageFormat::Png => write_new(dir, stem, format, |out| {
            let mut encoder = png::Encoder::new(out, width, height);
            encoder.set_color(png::ColorType::Rgb);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().map_err(png_error)?;
            let mut stream = writer.stream_writer().map_err(png_error)?;
            for _ in 0..height {
                if let Err(e) = rows.read_exact(&mut row) {
                    return Ok(Err(e));
                }
                rgb.clear();
                push_rgb(&mut rgb, &row);
                if let Err(e) = stream.write_all(&rgb) {
                    return Ok(Err(e));
                }
            }
            stream.finish().map_err(png_error)?;
            Ok(Ok(()))
        }),
        ImageFormat::Jpeg => {
            let mut pixels = Vec::new();
            for _ in 0..height {
                rows.read_exact(&mut row).map_err(|source| SaveError::Io {
                    path: dir.to_owned(),
                    source,
                })?;
                push_rgb(&mut pixels, &row);
            }
            let mut bytes = Vec::new();
            JpegEncoder::new_with_quality(&mut bytes, jpeg_quality).write_image(
                &pixels,
                width,
                height,
                ExtendedColorType::Rgb8,
            )?;
            write_new(dir, stem, format, |out| Ok(out.write_all(&bytes)))
        }
    }
}

fn push_rgb(rgb: &mut Vec<u8>, bgra: &[u8]) {
    rgb.extend(
        bgra.as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| [p[2], p[1], p[0]]),
    );
}

fn png_error(e: png::EncodingError) -> SaveError {
    SaveError::Png(e.to_string())
}

/// 겹치지 않는 이름의 새 파일을 만들어 `write`로 내용을 쓴다. 실패하면 만든 파일을 지운다.
///
/// `write`의 바깥 오류는 형식 변환 실패, 안쪽 오류는 읽기·쓰기 실패다.
fn write_new(
    dir: &Path,
    stem: &str,
    format: ImageFormat,
    write: impl FnOnce(&mut BufWriter<&File>) -> Result<io::Result<()>, SaveError>,
) -> Result<PathBuf, SaveError> {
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
        let path = dir.join(candidate_file_name(stem, number, extension));
        let file = match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => file,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(io_error(&path, e)),
        };
        let mut out = BufWriter::new(&file);
        let written = write(&mut out).and_then(|result| {
            result
                .and_then(|()| out.flush())
                .and_then(|()| file.sync_all())
                .map_err(|e| io_error(&path, e))
        });
        drop(out);
        if let Err(e) = written {
            drop(file);
            // 방금 만든 반쪽 파일만 지운다. 지우기에 실패해도 원래 원인을 알린다.
            let _ = fs::remove_file(&path);
            return Err(e);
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
    fn rows_are_saved_like_a_frame_and_short_input_leaves_nothing() {
        let dir = std::env::temp_dir().join(format!("KCapture-rows-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let data: Vec<u8> = (0..4 * 5u8).flat_map(|i| [i, i * 2, i * 3, 255]).collect();
        for format in [ImageFormat::Png, ImageFormat::Jpeg] {
            let path = save_rows_new(&mut data.as_slice(), (4, 5), &dir, "r", format, 90).unwrap();
            assert_eq!(image::open(&path).unwrap().to_rgb8().dimensions(), (4, 5));
        }
        let png = image::open(dir.join("r.png")).unwrap().to_rgb8();
        assert_eq!(png.get_pixel(3, 4).0, [57, 38, 19]);

        let short = save_rows_new(&mut &data[..20], (4, 5), &dir, "s", ImageFormat::Png, 90);
        assert!(short.is_err());
        assert!(!dir.join("s.png").exists());
        fs::remove_dir_all(&dir).unwrap();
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
