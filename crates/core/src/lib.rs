//! K캡처 공통 타입, 오류, 설정.

mod error;
pub mod settings;
mod types;

pub use error::Error;
pub use types::{CaptureTarget, Frame, MonitorId, PixelFormat, Rect, WindowId};
