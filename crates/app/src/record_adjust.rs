//! 녹화를 시작하기 전에 영역을 고치게 한다. 다른 캡처 방식처럼 안을 끌면 옮기고, 모서리와 변을
//! 끌면 크기를 바꾼다.
//!
//! 테두리 창은 평소 클릭을 아래 창으로 넘긴다. 마우스가 영역 위에 있거나 끄는 동안에만 창이
//! 클릭을 받게 바꾼다. 카운트다운과 녹화 중에는 지켜보지 않으므로 클릭이 모두 아래로 간다.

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
/// 테두리에서 이 거리 안이면 모서리나 변을 잡는다. 화면(record.css)의 크기와 맞춘다.
const REACH: f64 = 8.0;
/// 고칠 수 있는 가장 작은 변의 길이.
pub const MIN_SIDE: f64 = 40.0;

/// `point`가 영역의 안이나 모서리·변 위에 있는지 여부.
pub fn on_area(region: Region, point: (f64, f64)) -> bool {
    let (x, y, w, h) = region;
    contains(
        (x - REACH, y - REACH, w + REACH * 2.0, h + REACH * 2.0),
        point,
    )
}

/// `point`가 크기를 바꾸는 모서리·변 위에 있는지 여부.
pub fn on_edge(region: Region, point: (f64, f64)) -> bool {
    let (x, y, w, h) = region;
    let deep = (x + REACH, y + REACH, w - REACH * 2.0, h - REACH * 2.0);
    on_area(region, point) && !contains(deep, point)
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

/// 영역 고치기를 지켜보는 작업. 버리면 끝내고 테두리 창이 다시 클릭을 넘기게 한다.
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

/// `window` 창의 영역 고치기를 지켜보기 시작한다. `region`은 지금 영역을, `blocked`는 그 지점을
/// 다른 창이 쓰는지 알린다. 모서리·변 위에 있거나 끄는 동안에는 `holding`이 참이며, 그때는
/// 원래 커서를 보여 준다.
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
            if let Some(border) = app.get_webview_window(window)
                && let Err(e) = border.set_ignore_cursor_events(!yes)
            {
                eprintln!("영역 고치기를 준비하지 못했습니다: {e}");
            }
        };
        let mut receiving = false;
        while !done.load(Ordering::SeqCst) {
            let point = kcapture_platform::pointer_position()
                .ok()
                .map(|(x, y)| (x - origin.0, y - origin.1));
            let area = region(&app);
            let pressed = kcapture_platform::button_down();
            // 누르고 있는 동안에는 바꾸지 않는다. 끌기가 끊기거나, 아래 창에서 시작한 끌기를
            // 가로채지 않게 한다.
            if !pressed {
                let over = point.is_some_and(|point| {
                    area.is_some_and(|r| on_area(r, point)) && !blocked(&app, point)
                });
                if over != receiving {
                    receiving = over;
                    receive(over);
                }
            }
            let edge = point.zip(area).is_some_and(|(point, r)| on_edge(r, point));
            holding.store(receiving && (pressed || edge), Ordering::SeqCst);
            thread::sleep(TICK);
        }
        holding.store(false, Ordering::SeqCst);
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
    fn inside_moves_and_edges_resize() {
        let region = (100.0, 100.0, 400.0, 200.0);
        // 안쪽은 이동, 모서리와 변의 어느 곳이든 크기 조정이다.
        assert!(on_area(region, (300.0, 200.0)) && !on_edge(region, (300.0, 200.0)));
        for point in [
            (95.0, 105.0),
            (200.0, 100.0),
            (506.0, 250.0),
            (300.0, 296.0),
        ] {
            assert!(on_edge(region, point), "{point:?}");
        }
        // 영역에서 벗어난 곳은 아래 창의 몫이다.
        assert!(!on_area(region, (300.0, 80.0)));
        assert!(!on_area(region, (520.0, 200.0)));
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
