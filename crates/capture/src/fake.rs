//! 실제 화면 없이 시험할 때 쓰는 가짜 구현.

use std::time::Duration;

use kcapture_core::{CaptureTarget, Error, Frame, MonitorId, MonitorInfo, PixelFormat};

use crate::{CaptureError, FrameSource, ScreenCapturer, crop};

/// 정해진 모니터 목록을 돌려주고 단색 화면을 찍는 가짜 구현.
#[derive(Debug, Clone)]
pub struct FakeCapturer {
    monitors: Vec<MonitorInfo>,
}

impl FakeCapturer {
    /// 주어진 크기의 모니터들을 만든다. 첫 번째가 주 모니터이고 식별 번호는 100부터다.
    pub fn new(sizes: &[(u32, u32)]) -> Self {
        let monitors = (100..)
            .zip(sizes)
            .map(|(id, &(width, height))| MonitorInfo {
                id: MonitorId(id),
                width,
                height,
                scale: 1.0,
                is_primary: id == 100,
                is_builtin: id == 100,
                origin: (0.0, 0.0),
            })
            .collect();
        Self { monitors }
    }
}

/// 한 장을 한 번만 주고 그 뒤에는 변화가 없는 가짜 연속 수집.
struct Still(Option<Frame>);

impl FrameSource for Still {
    fn next_frame(&mut self, _timeout: Duration) -> Result<Option<Frame>, CaptureError> {
        Ok(self.0.take())
    }
}

impl ScreenCapturer for FakeCapturer {
    fn watch(&self, target: &CaptureTarget) -> Result<Box<dyn FrameSource>, CaptureError> {
        Ok(Box::new(Still(Some(self.grab(target)?))))
    }

    fn monitors(&self) -> Result<Vec<MonitorInfo>, CaptureError> {
        Ok(self.monitors.clone())
    }

    fn grab(&self, target: &CaptureTarget) -> Result<Frame, CaptureError> {
        let (id, region) = match *target {
            CaptureTarget::Monitor { id } => (id, None),
            CaptureTarget::Region { monitor, rect } => (monitor, Some(rect)),
            CaptureTarget::Window { .. } => return Err(Error::Unsupported("창 캡처").into()),
        };
        let m = self
            .monitors
            .iter()
            .find(|m| m.id == id)
            .ok_or(CaptureError::MonitorNotFound(id))?;
        // BGRA 순서: 파랑 10, 초록 20, 빨강 30.
        let data = [10, 20, 30, 255].repeat(m.width as usize * m.height as usize);
        let frame = Frame::new(m.width, m.height, PixelFormat::Bgra8, Duration::ZERO, data)?;
        match region {
            Some(rect) => crop(&frame, rect),
            None => Ok(frame),
        }
    }
}
