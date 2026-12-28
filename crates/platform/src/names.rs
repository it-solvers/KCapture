//! 안내 글에 쓰는 OS별 이름.

/// 항상 떠 있는 K캡처 아이콘이 놓이는 곳.
pub const TRAY_NAME: &str = if cfg!(windows) {
    "작업 표시줄 아이콘"
} else if cfg!(target_os = "linux") {
    "상단 표시줄 아이콘"
} else {
    "메뉴 막대"
};

/// 단축키에 함께 눌러야 하는 키의 이름.
pub const MODIFIER_NAMES: &str = if cfg!(windows) {
    "Ctrl, Alt, Win"
} else if cfg!(target_os = "linux") {
    "Ctrl, Alt, Super"
} else {
    "Control, Option(Alt), Command"
};
