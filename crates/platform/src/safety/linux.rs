use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};

use gtk::prelude::*;
use x11rb::protocol::randr::ConnectionExt as _;

use super::DisplayState;
use crate::x11::x11;

/// 화면의 지금 상태. 연결이 끊겼으면 `None`이다.
pub fn display_state(id: u32) -> Option<DisplayState> {
    let x = x11()?;
    let reply = x
        .connection
        .randr_get_monitors(x.root, true)
        .ok()?
        .reply()
        .ok()?;
    let m = reply.monitors.into_iter().find(|m| m.name == id)?;
    Some(DisplayState {
        pixels: (u64::from(m.width), u64::from(m.height)),
        bounds: (
            f64::from(m.x),
            f64::from(m.y),
            f64::from(m.width),
            f64::from(m.height),
        ),
    })
}

/// 화면이 잠겨 있거나 화면 보호기가 켜졌는지 여부. 알 수 없으면 아니라고 본다.
pub fn screen_unavailable(_id: u32) -> bool {
    Command::new("gdbus")
        .args([
            "call",
            "--session",
            "--dest=org.gnome.ScreenSaver",
            "--object-path=/org/gnome/ScreenSaver",
            "--method=org.gnome.ScreenSaver.GetActive",
        ])
        .output()
        .is_ok_and(|out| out.status.success() && out.stdout.starts_with(b"(true"))
}

static ASKING: AtomicBool = AtomicBool::new(false);

/// 질문 창을 띄우고 누른 버튼의 번호(0부터)를 돌려준다. 메인 스레드가 아니면 `None`이다.
pub fn ask(title: &str, message: &str, buttons: &[&str]) -> Option<usize> {
    if !gtk::is_initialized_main_thread() {
        // 창 도구를 켜기 전(이미 실행 중이라는 안내 등)에는 여기서 켠다.
        if gtk::is_initialized() || gtk::init().is_err() {
            return None;
        }
    }
    let dialog = gtk::MessageDialog::new(
        None::<&gtk::Window>,
        gtk::DialogFlags::MODAL,
        gtk::MessageType::Question,
        gtk::ButtonsType::None,
        title,
    );
    dialog.set_secondary_text(Some(message));
    for (index, button) in buttons.iter().enumerate() {
        dialog.add_button(button, gtk::ResponseType::Other(u16::try_from(index).ok()?));
    }
    dialog.set_keep_above(true);
    ASKING.store(true, Ordering::SeqCst);
    let answer = dialog.run();
    ASKING.store(false, Ordering::SeqCst);
    // SAFETY: 방금 만든 창이며 이 뒤로 쓰지 않는다.
    unsafe { dialog.destroy() };
    match answer {
        gtk::ResponseType::Other(index) => Some(usize::from(index)),
        _ => None,
    }
}

/// [`ask`]의 질문 창이 떠 있는지 여부.
pub fn is_asking() -> bool {
    ASKING.load(Ordering::SeqCst)
}
