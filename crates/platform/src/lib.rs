//! OS 기능 연결: 클립보드, 파일 열기, 단축키 표기. 권한 확인은 이후에 넣는다.

mod clipboard;
mod open;
mod shortcut;

pub use clipboard::{ClipboardError, copy_image};
pub use open::{OpenError, open_file, reveal_file};
pub use shortcut::{is_system_capture_shortcut, shortcut_label};
