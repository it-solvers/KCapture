//! ScreenCaptureKit(애플의 화면 캡처 프레임워크) 시험 보조 함수.
use crate::Res;
use screencapturekit::cm::{CMSampleBufferExt, CMSampleBufferSCExt, SCFrameStatus};
use screencapturekit::cv::CVPixelBufferLockFlags;
use screencapturekit::prelude::*;
use screencapturekit::screenshot_manager::{CGImageExt, SCScreenshotManager};
use std::sync::mpsc::{sync_channel, SyncSender};
use std::time::Duration;

/// RGBA(빨강·초록·파랑·투명도) 순서의 화면 한 장.
pub struct Image {
    /// 가로 픽셀.
    pub width: usize,
    /// 세로 픽셀.
    pub height: usize,
    /// 줄 사이 여백이 없는 픽셀 데이터.
    pub rgba: Vec<u8>,
}

/// 첫 번째 모니터와 현재 공유 가능한 목록을 돌려준다.
pub fn main_display() -> Res<(SCShareableContent, SCDisplay)> {
    let content = SCShareableContent::get()?;
    let display = content.displays().into_iter().next().ok_or("모니터 없음")?;
    Ok((content, display))
}

/// macOS 14 이상의 단일 캡처 방식.
pub fn screenshot(filter: &SCContentFilter, config: &SCStreamConfiguration) -> Res<Image> {
    let img = SCScreenshotManager::capture_image(filter, config)?;
    Ok(Image {
        width: img.width(),
        height: img.height(),
        rgba: img.rgba_data()?,
    })
}

struct OneFrame(SyncSender<Image>);

impl SCStreamOutputTrait for OneFrame {
    fn did_output_sample_buffer(&self, sample: CMSampleBuffer, kind: SCStreamOutputType) {
        if !matches!(kind, SCStreamOutputType::Screen)
            || !matches!(sample.frame_status(), Some(SCFrameStatus::Complete))
        {
            return;
        }
        if let Some(img) = frame_to_image(&sample) {
            // 첫 장만 필요하므로 이후 실패는 무시한다.
            let _ = self.0.try_send(img);
        }
    }
}

/// 영상 프레임에서 줄 여백을 뺀 BGRA 데이터와 가로·세로를 꺼낸다.
pub fn frame_to_bgra(sample: &CMSampleBuffer) -> Option<(usize, usize, Vec<u8>)> {
    let buffer = sample.pixel_buffer()?;
    let guard = buffer.lock(CVPixelBufferLockFlags::READ_ONLY).ok()?;
    let (width, height, stride) = (guard.width(), guard.height(), guard.bytes_per_row());
    let base = guard.base_address();
    if base.is_null() {
        return None;
    }
    // SAFETY: 잠금이 유지되는 동안 base부터 stride * height 바이트가 유효하다.
    let data = unsafe { std::slice::from_raw_parts(base, stride * height) };
    let mut bgra = Vec::with_capacity(width * height * 4);
    for row in data.chunks_exact(stride) {
        bgra.extend_from_slice(&row[..width * 4]);
    }
    Some((width, height, bgra))
}

/// BGRA 영상 프레임을 [`Image`]로 바꾼다.
pub fn frame_to_image(sample: &CMSampleBuffer) -> Option<Image> {
    let (width, height, mut rgba) = frame_to_bgra(sample)?;
    for p in rgba.as_chunks_mut::<4>().0 {
        p.swap(0, 2);
    }
    Some(Image {
        width,
        height,
        rgba,
    })
}

/// 영상 스트림을 열어 첫 프레임 한 장을 가져온다(macOS 13에서도 쓰는 방식).
pub fn stream_frame(filter: &SCContentFilter, config: &SCStreamConfiguration) -> Res<Image> {
    let (tx, rx) = sync_channel(1);
    let mut stream = SCStream::new(filter, config)?;
    stream.add_output_handler(OneFrame(tx), SCStreamOutputType::Screen)?;
    stream.start_capture()?;
    let img = rx.recv_timeout(Duration::from_secs(5));
    stream.stop_capture()?;
    Ok(img?)
}
