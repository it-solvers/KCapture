//! K캡처 공통 타입, 오류, 설정.

mod error;
pub mod file_name;
pub mod library;
mod monitor;
pub mod mp4;
pub mod selection;
pub mod settings;
mod types;

pub use error::Error;
pub use monitor::{MonitorInfo, scale_from_resources};
pub use types::{CaptureTarget, Frame, MonitorId, PixelFormat, Rect, WindowId};
