//! OS 기능 연결. M2에는 클립보드가 있고, 권한 확인과 전역 단축키는 이후에 넣는다.

mod clipboard;

pub use clipboard::{ClipboardError, copy_image};
