//! 단축키 문자열(`Alt+Shift+1` 형식)의 OS별 표기와 OS 기본 단축키와의 겹침.

/// 키 조합을 수정 키 집합과 마지막 키로 나눈다.
fn parts(shortcut: &str) -> (Vec<&'static str>, String) {
    let mut modifiers = Vec::new();
    let mut key = String::new();
    for part in shortcut.split('+') {
        let part = part.trim();
        match part.to_ascii_lowercase().as_str() {
            "control" | "ctrl" => modifiers.push("control"),
            "alt" | "option" => modifiers.push("alt"),
            "shift" => modifiers.push("shift"),
            "super" | "cmd" | "command" | "meta" => modifiers.push("super"),
            "cmdorctrl" | "commandorcontrol" => modifiers.push(if cfg!(target_os = "macos") {
                "super"
            } else {
                "control"
            }),
            _ => key = part.to_ascii_uppercase(),
        }
    }
    // macOS 메뉴의 표기 순서.
    let order = ["control", "alt", "shift", "super"];
    modifiers.sort_by_key(|m| order.iter().position(|o| o == m));
    modifiers.dedup();
    (modifiers, key)
}

/// 화면에 보여 줄 표기.
#[cfg(target_os = "macos")]
pub fn shortcut_label(shortcut: &str) -> String {
    let (modifiers, key) = parts(shortcut);
    let symbols: String = modifiers
        .iter()
        .map(|m| match *m {
            "control" => "⌃",
            "alt" => "⌥",
            "shift" => "⇧",
            _ => "⌘",
        })
        .collect();
    format!("{symbols}{key}")
}

/// 화면에 보여 줄 표기.
#[cfg(not(target_os = "macos"))]
pub fn shortcut_label(shortcut: &str) -> String {
    let (modifiers, key) = parts(shortcut);
    let mut names: Vec<&str> = modifiers
        .iter()
        .map(|m| match *m {
            "control" => "Ctrl",
            "alt" => "Alt",
            "shift" => "Shift",
            _ => "Win",
        })
        .collect();
    names.push(&key);
    names.join("+")
}

/// OS의 기본 화면 캡처 단축키와 겹치는지 여부. macOS의 ⇧⌘3, ⇧⌘4, ⇧⌘5를 확인한다.
pub fn is_system_capture_shortcut(shortcut: &str) -> bool {
    let (modifiers, key) = parts(shortcut);
    cfg!(target_os = "macos")
        && modifiers == ["shift", "super"]
        && matches!(key.as_str(), "3" | "4" | "5")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_in_menu_order() {
        let (m, k) = parts("Shift+Alt+l");
        assert_eq!(m, ["alt", "shift"]);
        assert_eq!(k, "L");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn mac_labels_and_system_conflicts() {
        assert_eq!(shortcut_label("Alt+Shift+1"), "⌥⇧1");
        assert_eq!(shortcut_label("CmdOrCtrl+Q"), "⌘Q");
        assert!(is_system_capture_shortcut("Super+Shift+4"));
        assert!(!is_system_capture_shortcut("Alt+Shift+4"));
    }
}
