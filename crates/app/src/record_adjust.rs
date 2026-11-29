//! 녹화를 시작하기 전에 테두리의 손잡이로 영역을 고치게 한다.
//!
//! 테두리 창은 클릭을 아래 창으로 넘긴다. 마우스가 손잡이 위에 있거나 손잡이를 끄는 동안에만
//! 창이 클릭을 받게 바꾸므로, 영역 안쪽의 프로그램은 계속 쓸 수 있다.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use kcapture_core::selection::{Size, view_to_image};
use kcapture_core::{MonitorInfo, Rect};
use tauri::{AppHandle, Manager};

/// 모니터 왼쪽 위 기준의 화면 좌표로 나타낸 영역(왼쪽, 위, 너비, 높이).
pub type Region = (f64, f64, f64, f64);

/// 마우스 위치를 확인하는 간격.
const TICK: Duration = Duration::from_millis(16);
/// 손잡이 가운데에서 이 거리 안이면 잡을 수 있다. 화면(record-border.js)의 크기와 맞춘다.
const REACH: f64 = 12.0;
/// 이동 손잡이의 크기.
const GRIP: (f64, f64) = (76.0, 22.0);
/// 이동 손잡이를 영역 위에 둘 때의 높이 차이와, 자리가 없어 안에 둘 때의 차이.
const GRIP_ABOVE: f64 = 28.0;
const GRIP_INSIDE: f64 = 10.0;
/// 고칠 수 있는 가장 작은 변의 길이.
pub const MIN_SIDE: f64 = 40.0;

/// `point`가 크기 조절 손잡이나 이동 손잡이 위에 있는지 여부. 위쪽 가운데는 이동 손잡이의
/// 자리라서 크기 조절 손잡이가 없다.
pub fn on_handle(region: Region, point: (f64, f64)) -> bool {
    let (x, y, w, h) = region;
    let (px, py) = point;
    let handles = [
        (x, y),
        (x + w, y),
        (x, y + h / 2.0),
        (x + w, y + h / 2.0),
        (x, y + h),
        (x + w / 2.0, y + h),
        (x + w, y + h),
    ];
    let grip_left = x + (w - GRIP.0) / 2.0;
    let grip_top = if y >= GRIP_ABOVE {
        y - GRIP_ABOVE
    } else {
        y + GRIP_INSIDE
    };
    handles
        .iter()
        .any(|&(hx, hy)| (px - hx).abs() <= REACH && (py - hy).abs() <= REACH)
        || contains((grip_left, grip_top, GRIP.0, GRIP.1), point)
}

/// `point`가 `area` 안에 있는지 여부.
pub fn contains(area: Region, point: (f64, f64)) -> bool {
    let (x, y, w, h) = area;
    point.0 >= x && point.0 <= x + w && point.1 >= y && point.1 <= y + h
}

/// 화면에서 고친 영역을 모니터의 물리 픽셀 영역으로 바꾼다. 화면을 벗어나거나 너무 작으면
/// 맞춘다.
pub fn image_rect(info: &MonitorInfo, region: Region) -> Rect {
    let view = info.logical_size();
    let side = |length: f64, screen: f64| length.max(MIN_SIDE).min(screen);
    let (w, h) = (side(region.2, view.0), side(region.3, view.1));
    let x = region.0.clamp(0.0, view.0 - w);
    let y = region.1.clamp(0.0, view.1 - h);
    let image = Size {
        w: info.width,
        h: info.height,
    };
    let (left, top) = view_to_image((x, y), view, image);
    let (right, bottom) = view_to_image((x + w, y + h), view, image);
    Rect {
        x: left,
        y: top,
        w: right.abs_diff(left),
        h: bottom.abs_diff(top),
    }
}

/// 손잡이를 지켜보는 작업. 버리면 끝내고 테두리 창이 다시 클릭을 넘기게 한다.
pub struct Adjuster {
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl Drop for Adjuster {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(worker) = self.worker.take() {
            // 끝낸 스레드가 창을 되돌린다.
            let _ = worker.join();
        }
    }
}

/// `window` 창의 손잡이를 지켜보기 시작한다. `region`은 지금 영역을, `blocked`는 그 지점을 다른
/// 창이 쓰는지 알린다. 클릭을 받는 동안에는 `holding`이 참이다.
pub fn start(
    app: &AppHandle,
    window: &'static str,
    origin: (f64, f64),
    holding: Arc<AtomicBool>,
    region: impl Fn(&AppHandle) -> Option<Region> + Send + 'static,
    blocked: impl Fn(&AppHandle, (f64, f64)) -> bool + Send + 'static,
) -> Adjuster {
    let stop = Arc::new(AtomicBool::new(false));
    let (app, done) = (app.clone(), Arc::clone(&stop));
    let worker = thread::spawn(move || {
        let receive = |yes: bool| {
            holding.store(yes, Ordering::SeqCst);
            if let Some(border) = app.get_webview_window(window)
                && let Err(e) = border.set_ignore_cursor_events(!yes)
            {
                eprintln!("영역 손잡이를 준비하지 못했습니다: {e}");
            }
        };
        let mut receiving = false;
        while !done.load(Ordering::SeqCst) {
            // 누르고 있는 동안에는 바꾸지 않는다. 끌기가 끊기거나, 아래 창에서 시작한 끌기를
            // 가로채지 않게 한다.
            if !kcapture_platform::button_down() {
                let over = kcapture_platform::pointer_position().is_ok_and(|(x, y)| {
                    let point = (x - origin.0, y - origin.1);
                    region(&app).is_some_and(|r| on_handle(r, point)) && !blocked(&app, point)
                });
                if over != receiving {
                    receiving = over;
                    receive(over);
                }
            }
            thread::sleep(TICK);
        }
        if receiving {
            receive(false);
        }
    });
    Adjuster {
        stop,
        worker: Some(worker),
    }
}

#[cfg(test)]
mod tests {
    use kcapture_core::MonitorId;

    use super::*;

    #[test]
    fn only_handles_take_the_mouse() {
        let region = (100.0, 100.0, 400.0, 200.0);
        // 모서리, 변의 가운데, 위쪽의 이동 손잡이.
        assert!(on_handle(region, (95.0, 105.0)));
        assert!(on_handle(region, (500.0, 200.0)));
        assert!(on_handle(region, (300.0, 306.0)));
        assert!(on_handle(region, (300.0, 80.0)));
        // 안쪽과 손잡이 사이의 변은 아래 창의 몫이다.
        assert!(!on_handle(region, (300.0, 200.0)));
        assert!(!on_handle(region, (200.0, 100.0)));
    }

    #[test]
    fn move_grip_goes_inside_when_the_area_touches_the_top() {
        let region = (0.0, 0.0, 400.0, 200.0);
        assert!(on_handle(region, (200.0, 20.0)));
        assert!(!on_handle(region, (200.0, 60.0)));
    }

    #[test]
    fn edited_area_stays_on_screen_and_not_too_small() {
        let info = MonitorInfo {
            id: MonitorId(1),
            width: 2000,
            height: 1000,
            scale: 2.0,
            is_primary: true,
            is_builtin: true,
            origin: (0.0, 0.0),
        };
        let rect = |region| {
            let r = image_rect(&info, region);
            (r.x, r.y, r.w, r.h)
        };
        assert_eq!(rect((10.0, 20.0, 300.0, 200.0)), (20, 40, 600, 400));
        assert_eq!(rect((900.0, -50.0, 300.0, 10.0)), (1400, 0, 600, 80));
    }
}
