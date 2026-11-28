use kcapture_core::{CaptureTarget, Error, Frame, MonitorInfo};

use crate::{CaptureError, FrameSource, ScreenCapturer};

pub(crate) struct UnsupportedCapturer;

impl ScreenCapturer for UnsupportedCapturer {
    fn monitors(&self) -> Result<Vec<MonitorInfo>, CaptureError> {
        Err(Error::Unsupported("이 운영체제의 화면 캡처").into())
    }

    fn grab(&self, _target: &CaptureTarget) -> Result<Frame, CaptureError> {
        Err(Error::Unsupported("이 운영체제의 화면 캡처").into())
    }

    fn watch(&self, _target: &CaptureTarget) -> Result<Box<dyn FrameSource>, CaptureError> {
        Err(Error::Unsupported("이 운영체제의 연속 화면 수집").into())
    }
}
