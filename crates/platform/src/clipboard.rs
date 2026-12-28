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
    set(arboard::ImageData {
        width: frame.width() as usize,
        height: frame.height() as usize,
        bytes: rgba.into(),
    })
}

#[cfg(not(target_os = "linux"))]
fn set(image: arboard::ImageData<'_>) -> Result<(), ClipboardError> {
    arboard::Clipboard::new()?.set_image(image)?;
    Ok(())
}

/// X11의 클립보드는 복사한 프로그램이 내용을 들고 있어야 하므로 연결을 버리지 않는다.
#[cfg(target_os = "linux")]
fn set(image: arboard::ImageData<'_>) -> Result<(), ClipboardError> {
    use std::sync::{Mutex, PoisonError};

    static KEPT: Mutex<Option<arboard::Clipboard>> = Mutex::new(None);
    let mut kept = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
    let clipboard = match kept.take() {
        Some(clipboard) => clipboard,
        None => arboard::Clipboard::new()?,
    };
    kept.insert(clipboard).set_image(image)?;
    Ok(())
}
