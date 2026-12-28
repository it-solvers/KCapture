//! OS 기능 연결: 클립보드, 파일 열기, 휴지통, 단축키 표기, 권한 확인. 권한 확인은 이후에 넣는다.

mod clipboard;
mod console;
mod cursor;
mod log;
mod names;
mod open;
mod overlay;
mod permissions;
mod pointer;
mod power;
mod safety;
mod shortcut;
mod single;
mod trash;
#[cfg(windows)]
mod win_monitors;
#[cfg(target_os = "linux")]
mod x11;

pub use clipboard::{ClipboardError, copy_image};
pub use console::attach_parent_console;
pub use cursor::{CursorImage, button_down, click_count, cursor_image, set_cursor_hidden};
pub use log::{keep_errors_in, log_path};
pub use names::{MODIFIER_NAMES, TRAY_NAME};
pub use open::{OpenError, open_file, reveal_file};
pub use overlay::{place_below_menu_bar, raise_above_menu_bar, set_window_alpha};
pub use permissions::{Permission, is_granted, open_permission_settings};
pub use pointer::{InputError, pointer_position, scroll_down, warp_pointer};
pub use power::KeepAwake;
pub use safety::{
    DisplayState, OS_ASKS_BEFORE_QUIT, ask, display_state, free_space, guard_quit, is_asking,
    screen_unavailable, set_sudden_termination,
};
pub use shortcut::{is_system_capture_shortcut, shortcut_label};
pub use single::{Instance, single_instance};
pub use trash::{TrashError, move_to_trash};
