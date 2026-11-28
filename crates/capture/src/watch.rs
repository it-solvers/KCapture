use std::time::Duration;

use kcapture_core::Frame;

use crate::CaptureError;

/// 화면을 계속 받는 곳.
pub trait FrameSource: Send {
    /// 새 프레임을 `timeout`까지 기다린다. 그동안 화면이 바뀌지 않았으면 `None`이다.
    ///
    /// 받는 쪽이 느리면 오래된 프레임은 건너뛰고 가장 최근 것을 준다.
    fn next_frame(&mut self, timeout: Duration) -> Result<Option<Frame>, CaptureError>;
}
