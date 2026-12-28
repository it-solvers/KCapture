//! X11(리눅스의 화면 방식) 구현. Wayland에서는 다른 프로그램의 화면을 읽을 수 없어 지원하지 않는다.

use std::thread;
use std::time::{Duration, Instant};

use kcapture_core::{
    CaptureTarget, Error, Frame, MonitorId, MonitorInfo, PixelFormat, Rect, scale_from_resources,
};
use x11rb::connection::Connection;
use x11rb::protocol::randr::ConnectionExt as _;
use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _, ImageFormat};
use x11rb::rust_connection::RustConnection;

use crate::{CaptureError, FrameSource, ScreenCapturer};

/// 1초에 받는 기본 최대 프레임 수.
const DEFAULT_FPS: u32 = 30;

pub(crate) struct X11Capturer;

fn failed(e: impl std::fmt::Display) -> CaptureError {
    CaptureError::Failed(e.to_string())
}

/// 화면에 연결하고 맨 아래 창(root)을 돌려준다.
fn connect() -> Result<(RustConnection, u32), CaptureError> {
    // Wayland의 X 호환 화면은 검은 그림만 주므로 이유를 알린다.
    if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        return Err(failed(
            "Wayland 화면에서는 캡처할 수 없습니다. 로그인 화면의 톱니바퀴에서 \"Ubuntu on Xorg\"를 골라 다시 로그인하세요",
        ));
    }
    let (connection, screen) = x11rb::connect(None).map_err(failed)?;
    let root = connection
        .setup()
        .roots
        .get(screen)
        .ok_or_else(|| failed("화면이 없습니다"))?
        .root;
    Ok((connection, root))
}

fn scale(connection: &RustConnection, root: u32) -> f64 {
    let resources = connection
        .get_property(
            false,
            root,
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

/// 모니터의 정보와 전체 화면(root) 안에서의 픽셀 위치.
fn layout(
    connection: &RustConnection,
    root: u32,
) -> Result<Vec<(MonitorInfo, (i32, i32))>, CaptureError> {
    let reply = connection
        .randr_get_monitors(root, true)
        .map_err(failed)?
        .reply()
        .map_err(failed)?;
    let scale = scale(connection, root);
    let mut monitors = Vec::new();
    for m in reply.monitors {
        let name = connection
            .get_atom_name(m.name)
            .ok()
            .and_then(|cookie| cookie.reply().ok())
            .map(|r| String::from_utf8_lossy(&r.name).into_owned())
            .unwrap_or_default();
        let info = MonitorInfo {
            id: MonitorId(m.name),
            width: u32::from(m.width),
            height: u32::from(m.height),
            scale,
            is_primary: m.primary,
            is_builtin: name.starts_with("eDP") || name.starts_with("LVDS"),
            origin: (f64::from(m.x) / scale, f64::from(m.y) / scale),
        };
        monitors.push((info, (i32::from(m.x), i32::from(m.y))));
    }
    monitors.sort_by_key(|(m, _)| !m.is_primary);
    Ok(monitors)
}

fn find(
    connection: &RustConnection,
    root: u32,
    id: MonitorId,
) -> Result<(MonitorInfo, (i32, i32)), CaptureError> {
    layout(connection, root)?
        .into_iter()
        .find(|(m, _)| m.id == id)
        .ok_or(CaptureError::MonitorNotFound(id))
}

/// 전체 화면에서 `area`(root 좌표)를 읽는다. 커서는 들어가지 않는다.
fn read(connection: &RustConnection, root: u32, area: Rect) -> Result<Vec<u8>, CaptureError> {
    let small = |v: i32| i16::try_from(v).map_err(|_| CaptureError::InvalidRegion);
    let side = |v: u32| u16::try_from(v).map_err(|_| CaptureError::InvalidRegion);
    let image = connection
        .get_image(
            ImageFormat::Z_PIXMAP,
            root,
            small(area.x)?,
            small(area.y)?,
            side(area.w)?,
            side(area.h)?,
            u32::MAX,
        )
        .map_err(failed)?
        .reply()
        .map_err(failed)?;
    let mut data = image.data;
    if data.len() as u64 != u64::from(area.w) * u64::from(area.h) * 4 {
        return Err(failed(
            "이 화면의 색 형식은 지원하지 않습니다(24비트 색이 필요합니다)",
        ));
    }
    // 네 번째 바이트는 비어 있으므로 불투명하게 채운다.
    for pixel in data.as_chunks_mut::<4>().0 {
        pixel[3] = 255;
    }
    Ok(data)
}

/// 모니터 안의 `region`(없으면 모니터 전체)을 root 좌표로 바꾼다.
fn on_root(info: &MonitorInfo, at: (i32, i32), region: Option<Rect>) -> Result<Rect, CaptureError> {
    let region = region.unwrap_or(Rect {
        x: 0,
        y: 0,
        w: info.width,
        h: info.height,
    });
    let inside = |start: i32, len: u32, max: u32| {
        u32::try_from(start)
            .ok()
            .is_some_and(|s| len > 0 && s.checked_add(len).is_some_and(|end| end <= max))
    };
    if !inside(region.x, region.w, info.width) || !inside(region.y, region.h, info.height) {
        return Err(CaptureError::InvalidRegion);
    }
    Ok(Rect {
        x: at.0 + region.x,
        y: at.1 + region.y,
        ..region
    })
}

fn split(target: &CaptureTarget) -> Result<(MonitorId, Option<Rect>), CaptureError> {
    match *target {
        CaptureTarget::Monitor { id } => Ok((id, None)),
        CaptureTarget::Region { monitor, rect } => Ok((monitor, Some(rect))),
        CaptureTarget::Window { .. } => Err(Error::Unsupported("창 캡처").into()),
    }
}

impl ScreenCapturer for X11Capturer {
    fn monitors(&self) -> Result<Vec<MonitorInfo>, CaptureError> {
        let (connection, root) = connect()?;
        Ok(layout(&connection, root)?
            .into_iter()
            .map(|(m, _)| m)
            .collect())
    }

    fn grab(&self, target: &CaptureTarget) -> Result<Frame, CaptureError> {
        let (id, region) = split(target)?;
        let (connection, root) = connect()?;
        let (info, at) = find(&connection, root, id)?;
        let area = on_root(&info, at, region)?;
        let data = read(&connection, root, area)?;
        Ok(Frame::new(
            area.w,
            area.h,
            PixelFormat::Bgra8,
            Duration::ZERO,
            data,
        )?)
    }

    fn watch(&self, target: &CaptureTarget) -> Result<Box<dyn FrameSource>, CaptureError> {
        self.watch_at(target, DEFAULT_FPS)
    }

    fn watch_at(
        &self,
        target: &CaptureTarget,
        max_fps: u32,
    ) -> Result<Box<dyn FrameSource>, CaptureError> {
        let (id, region) = split(target)?;
        let (connection, root) = connect()?;
        let (info, at) = find(&connection, root, id)?;
        let area = on_root(&info, at, region)?;
        Ok(Box::new(Watch {
            connection,
            root,
            area,
            interval: Duration::from_secs(1) / max_fps.max(1),
            started: Instant::now(),
            read_at: None,
            last: Vec::new(),
        }))
    }
}

/// X11은 화면이 바뀐 것을 알려 주지 않으므로, 정한 간격으로 읽어 달라졌을 때만 준다.
struct Watch {
    connection: RustConnection,
    root: u32,
    area: Rect,
    interval: Duration,
    started: Instant,
    read_at: Option<Instant>,
    last: Vec<u8>,
}

impl FrameSource for Watch {
    fn next_frame(&mut self, timeout: Duration) -> Result<Option<Frame>, CaptureError> {
        let deadline = Instant::now() + timeout;
        loop {
            if let Some(due) = self.read_at.map(|t| t + self.interval) {
                let now = Instant::now();
                if due > deadline {
                    thread::sleep(deadline.saturating_duration_since(now));
                    return Ok(None);
                }
                thread::sleep(due.saturating_duration_since(now));
            }
            self.read_at = Some(Instant::now());
            let data = read(&self.connection, self.root, self.area)?;
            if data != self.last {
                self.last.clone_from(&data);
                return Ok(Some(Frame::new(
                    self.area.w,
                    self.area.h,
                    PixelFormat::Bgra8,
                    self.started.elapsed(),
                    data,
                )?));
            }
        }
    }
}
