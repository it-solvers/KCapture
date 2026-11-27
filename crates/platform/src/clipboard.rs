use kcapture_core::{Frame, PixelFormat};

/// 클립보드(복사·붙여넣기용 임시 저장 공간) 오류.
#[derive(Debug, thiserror::Error)]
#[error("클립보드에 복사하지 못했습니다. 다시 시도하세요. 원인: {0}")]
pub struct ClipboardError(#[from] arboard::Error);

/// 프레임을 이미지로 클립보드에 복사한다.
pub fn copy_image(frame: &Frame) -> Result<(), ClipboardError> {
    let mut rgba = frame.data().to_vec();
    match frame.format() {
        PixelFormat::Bgra8 => {
            for pixel in rgba.as_chunks_mut::<4>().0 {
                pixel.swap(0, 2);
                pixel[3] = u8::MAX;
            }
        }
    }
    arboard::Clipboard::new()?.set_image(arboard::ImageData {
        width: frame.width() as usize,
        height: frame.height() as usize,
        bytes: rgba.into(),
    })?;
    Ok(())
}
