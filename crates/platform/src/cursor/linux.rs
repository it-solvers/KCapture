use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU32, Ordering};

use x11rb::connection::Connection;
use x11rb::protocol::xfixes::ConnectionExt as _;

use super::CursorImage;
use crate::x11::x11;

/// 왼쪽, 가운데, 오른쪽 버튼이 눌린 표시.
const BUTTONS: u16 = 1 << 8 | 1 << 9 | 1 << 10;
const LEFT: u16 = 1 << 8;

/// 지금 화면에 보이는 커서 모양. X11의 커서는 이미 화면 픽셀 크기라 `scale`은 쓰지 않는다.
pub fn cursor_image(_scale: f64) -> Option<CursorImage> {
    let reply = x11()?
        .connection
        .xfixes_get_cursor_image()
        .ok()?
        .reply()
        .ok()?;
    let (width, height) = (u32::from(reply.width), u32::from(reply.height));
    if width == 0 || height == 0 {
        return None;
    }
    Some(CursorImage {
        width,
        height,
        hot: (
            u32::from(reply.xhot).min(width - 1),
            u32::from(reply.yhot).min(height - 1),
        ),
        // 투명도가 곱해진 ARGB 정수이므로, 낮은 바이트부터 놓으면 파랑·초록·빨강·투명도가 된다.
        data: reply
            .cursor_image
            .iter()
            .flat_map(|p| p.to_le_bytes())
            .collect(),
    })
}

fn mask() -> u16 {
    x11().and_then(|x| x.pointer()).map_or(0, |(_, mask)| mask)
}

/// 지금 마우스 왼쪽 버튼을 누르고 있는지 여부.
pub fn button_down() -> bool {
    mask() & LEFT != 0
}

/// 버튼을 누른 횟수. X11은 횟수를 알려 주지 않으므로 부를 때마다 새로 눌린 버튼을 센다.
/// 부르는 간격(영상 한 장)보다 짧은 클릭은 놓칠 수 있다.
pub fn click_count() -> u32 {
    static BEFORE: AtomicU16 = AtomicU16::new(0);
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let now = mask() & BUTTONS;
    if now & !BEFORE.swap(now, Ordering::SeqCst) != 0 {
        COUNT.fetch_add(1, Ordering::SeqCst);
    }
    COUNT.load(Ordering::SeqCst)
}

/// 다른 프로그램 위에서도 마우스 커서를 숨기거나(`true`) 되돌린다. 성공하면 참이다.
pub fn set_cursor_hidden(hidden: bool) -> bool {
    static HIDDEN: AtomicBool = AtomicBool::new(false);
    let Some(x) = x11() else {
        return false;
    };
    // 숨긴 횟수만큼 되돌려야 하므로 상태가 바뀔 때만 알린다.
    if HIDDEN.swap(hidden, Ordering::SeqCst) == hidden {
        return true;
    }
    let sent = if hidden {
        x.connection.xfixes_hide_cursor(x.root)
    } else {
        x.connection.xfixes_show_cursor(x.root)
    };
    sent.is_ok() && x.connection.flush().is_ok()
}
