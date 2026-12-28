//! X11(리눅스의 화면 방식) 연결. 프로그램이 끝날 때까지 하나를 함께 쓴다. 커서 숨김은 연결이
//! 살아 있어야 유지되고, 프로그램이 끝나면 X 서버가 되돌린다.

use std::sync::OnceLock;

use kcapture_core::scale_from_resources;
use x11rb::connection::Connection;
use x11rb::protocol::xfixes::ConnectionExt as _;
use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _};
use x11rb::rust_connection::RustConnection;

pub(crate) struct X11 {
    pub(crate) connection: RustConnection,
    pub(crate) root: u32,
}

impl X11 {
    /// 화면 배율.
    pub(crate) fn scale(&self) -> f64 {
        let resources = self
            .connection
            .get_property(
                false,
                self.root,
                AtomEnum::RESOURCE_MANAGER,
                AtomEnum::STRING,
                0,
                1 << 16,
            )
            .ok()
            .and_then(|cookie| cookie.reply().ok())
            .map(|reply| String::from_utf8_lossy(&reply.value).into_owned())
            .unwrap_or_default();
        scale_from_resources(&resources)
    }

    /// 마우스의 전체 화면 픽셀 위치와 눌린 버튼 표시.
    pub(crate) fn pointer(&self) -> Option<((i16, i16), u16)> {
        let reply = self
            .connection
            .query_pointer(self.root)
            .ok()?
            .reply()
            .ok()?;
        Some(((reply.root_x, reply.root_y), u16::from(reply.mask)))
    }
}

fn open() -> Option<X11> {
    let (connection, screen) = x11rb::connect(None).ok()?;
    let root = connection.setup().roots.get(screen)?.root;
    // XFixes는 판을 먼저 물어야 쓸 수 있다.
    connection.xfixes_query_version(5, 0).ok()?.reply().ok()?;
    Some(X11 { connection, root })
}

/// 화면에 연결할 수 없으면 `None`.
pub(crate) fn x11() -> Option<&'static X11> {
    static X: OnceLock<Option<X11>> = OnceLock::new();
    X.get_or_init(open).as_ref()
}
