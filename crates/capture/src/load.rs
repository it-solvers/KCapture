use std::path::Path;
use std::time::Duration;

use image::ImageReader;
use kcapture_core::{Frame, PixelFormat};

/// 저장된 이미지를 읽지 못했을 때의 오류.
#[derive(Debug, thiserror::Error)]
#[error("이미지를 읽지 못했습니다. 파일이 손상되었거나 지워졌을 수 있습니다: {0}")]
pub struct LoadError(String);

fn failed(e: impl std::fmt::Display) -> LoadError {
    LoadError(e.to_string())
}

fn reader(path: &Path) -> Result<ImageReader<std::io::BufReader<std::fs::File>>, LoadError> {
    ImageReader::open(path)
        .map_err(failed)?
        .with_guessed_format()
        .map_err(failed)
}

/// 이미지 파일의 가로·세로 픽셀. 파일 앞부분만 읽는다.
pub fn image_size(path: &Path) -> Result<(u32, u32), LoadError> {
    reader(path)?.into_dimensions().map_err(failed)
}

/// 이미지 파일 전체를 프레임으로 읽는다.
pub fn load_image(path: &Path) -> Result<Frame, LoadError> {
    let rgba = reader(path)?.decode().map_err(failed)?.into_rgba8();
    let (width, height) = rgba.dimensions();
    let mut data = rgba.into_raw();
    // RGBA를 BGRA로 바꾼다.
    for pixel in data.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Frame::new(width, height, PixelFormat::Bgra8, Duration::ZERO, data).map_err(failed)
}

#[cfg(test)]
mod tests {
    use kcapture_core::settings::ImageFormat;

    use super::*;
    use crate::save_new;

    #[test]
    fn saved_image_loads_with_same_size_and_colors() {
        let dir = std::env::temp_dir().join(format!("KCapture-load-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let data = [10, 20, 30, 255].repeat(6);
        let frame = Frame::new(3, 2, PixelFormat::Bgra8, Duration::ZERO, data).unwrap();
        let path = save_new(&frame, &dir, "a", ImageFormat::Png, 90).unwrap();
        assert_eq!(image_size(&path).unwrap(), (3, 2));
        assert_eq!(load_image(&path).unwrap(), frame);
        std::fs::write(&path, b"broken").unwrap();
        assert!(load_image(&path).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
