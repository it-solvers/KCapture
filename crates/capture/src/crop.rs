use kcapture_core::{Frame, Rect};

use crate::CaptureError;

/// 프레임에서 `rect`(물리 픽셀) 부분만 잘라 낸다. 크기는 `rect`와 정확히 같다.
pub fn crop(frame: &Frame, rect: Rect) -> Result<Frame, CaptureError> {
    let (x, y) = match (u32::try_from(rect.x), u32::try_from(rect.y)) {
        (Ok(x), Ok(y)) => (x, y),
        _ => return Err(CaptureError::InvalidRegion),
    };
    let inside = |start: u32, len: u32, max: u32| {
        len > 0 && start.checked_add(len).is_some_and(|end| end <= max)
    };
    if !inside(x, rect.w, frame.width()) || !inside(y, rect.h, frame.height()) {
        return Err(CaptureError::InvalidRegion);
    }
    let bytes = frame.format().bytes_per_pixel() as usize;
    let stride = frame.width() as usize * bytes;
    let row = rect.w as usize * bytes;
    let mut data = Vec::with_capacity(row * rect.h as usize);
    for line in frame
        .data()
        .chunks_exact(stride)
        .skip(y as usize)
        .take(rect.h as usize)
    {
        let start = x as usize * bytes;
        data.extend_from_slice(&line[start..start + row]);
    }
    Ok(Frame::new(
        rect.w,
        rect.h,
        frame.format(),
        frame.timestamp(),
        data,
    )?)
}

/// 가로·세로가 `max` 이하가 되도록 픽셀을 건너뛰어 줄인 작은 그림을 만든다.
pub fn thumbnail(frame: &Frame, max: (u32, u32)) -> Result<Frame, CaptureError> {
    let step = frame
        .width()
        .div_ceil(max.0.max(1))
        .max(frame.height().div_ceil(max.1.max(1)))
        .max(1) as usize;
    let bytes = frame.format().bytes_per_pixel() as usize;
    let stride = frame.width() as usize * bytes;
    let width = (frame.width() as usize).div_ceil(step);
    let height = (frame.height() as usize).div_ceil(step);
    let mut data = Vec::with_capacity(width * height * bytes);
    for line in frame.data().chunks_exact(stride.max(1)).step_by(step) {
        for pixel in line.chunks(bytes).step_by(step) {
            data.extend_from_slice(pixel);
        }
    }
    let size = |v: usize| u32::try_from(v).map_err(|_| CaptureError::InvalidRegion);
    Ok(Frame::new(
        size(width)?,
        size(height)?,
        frame.format(),
        frame.timestamp(),
        data,
    )?)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use kcapture_core::PixelFormat;

    use super::*;

    /// 픽셀마다 (x, y)를 적어 둔 4×3 프레임.
    fn frame() -> Frame {
        let data = (0..3u8)
            .flat_map(|y| (0..4u8).flat_map(move |x| [x, y, 0, 255]))
            .collect();
        Frame::new(4, 3, PixelFormat::Bgra8, Duration::ZERO, data).unwrap()
    }

    fn rect(x: i32, y: i32, w: u32, h: u32) -> Rect {
        Rect { x, y, w, h }
    }

    #[test]
    fn keeps_exact_pixels_and_size() {
        let part = crop(&frame(), rect(1, 1, 2, 2)).unwrap();
        assert_eq!((part.width(), part.height()), (2, 2));
        assert_eq!(
            part.data(),
            [1, 1, 0, 255, 2, 1, 0, 255, 1, 2, 0, 255, 2, 2, 0, 255]
        );
        assert_eq!(crop(&frame(), rect(0, 0, 4, 3)).unwrap(), frame());
    }

    #[test]
    fn thumbnail_fits_inside_limit() {
        let small = thumbnail(&frame(), (2, 2)).unwrap();
        assert_eq!((small.width(), small.height()), (2, 2));
        assert_eq!(&small.data()[4..8], [2, 0, 0, 255]);
        assert_eq!(thumbnail(&frame(), (100, 100)).unwrap(), frame());
    }

    #[test]
    fn rejects_outside_or_empty() {
        for r in [
            rect(-1, 0, 2, 2),
            rect(3, 0, 2, 1),
            rect(0, 2, 1, 2),
            rect(0, 0, 0, 1),
            rect(1, 0, u32::MAX, 1),
        ] {
            assert!(matches!(
                crop(&frame(), r),
                Err(CaptureError::InvalidRegion)
            ));
        }
    }
}
