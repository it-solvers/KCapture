//! 녹화를 준비하거나 녹화하는 동안, 영상에 들어갈 커서를 화면에도 보여 준다.
//!
//! 녹화 영역 안에서는 원래 커서를 숨기고 고른 커서를 테두리 창에 그린다. 테두리 창은 클릭을
//! 아래로 넘기며 영상에는 찍히지 않는다.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use kcapture_core::settings::{Settings, VideoSettings, default_config_path};
use kcapture_core::{MonitorInfo, Rect};
use kcapture_record::{PointerSource, Sprite};
use serde::Serialize;
use tauri::{AppHandle, Emitter};

use crate::record_pointer::ScreenPointer;

/// 화면의 커서를 옮기는 간격.
const TICK: Duration = Duration::from_millis(16);
/// 준비 화면에서 바꾼 커서 설정을 다시 읽는 간격.
const RELOAD: Duration = Duration::from_millis(300);

#[derive(Clone, PartialEq, Serialize)]
struct Picture {
    width: u32,
    height: u32,
    hot: (u32, u32),
    /// 영상과 같은 픽셀 데이터(파랑, 초록, 빨강, 불투명도).
    data: Vec<u8>,
}

/// 화면에 그릴 한 순간.
#[derive(Clone, Serialize)]
struct Live {
    /// 가리키는 점(모니터 기준 화면 좌표). 그리지 않을 때는 `None`.
    at: Option<(f64, f64)>,
    /// 모양이 바뀌었을 때만 보낸다.
    picture: Option<Picture>,
    /// 화면 좌표 1에 해당하는 그림의 픽셀 수.
    scale: f64,
    /// 클릭 원을 그릴지 여부.
    clicked: bool,
}

/// 실행 중인 표시. 버리면 끝내고 원래 커서를 되돌린다.
pub struct LiveCursor {
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl Drop for LiveCursor {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(worker) = self.worker.take() {
            // 끝낸 스레드가 커서를 되돌린다.
            let _ = worker.join();
        }
    }
}

/// `window` 창에 커서를 보여 주기 시작한다. `region_at`은 영역 왼쪽 위의 화면 좌표다.
/// `paused`가 참이거나 질문 창이 떠 있는 동안에는 그리지 않고 원래 커서를 보여 준다.
pub fn start(
    app: &AppHandle,
    window: &'static str,
    info: MonitorInfo,
    rect: Rect,
    region_at: (f64, f64),
    paused: Arc<AtomicBool>,
) -> LiveCursor {
    let stop = Arc::new(AtomicBool::new(false));
    let (app, done) = (app.clone(), Arc::clone(&stop));
    let worker = thread::spawn(move || {
        run(&app, window, &info, rect, region_at, &paused, &done);
    });
    LiveCursor {
        stop,
        worker: Some(worker),
    }
}

fn video_settings() -> Option<VideoSettings> {
    default_config_path()
        .and_then(|path| Settings::load(&path))
        .map(|s| s.video)
        .ok()
}

fn run(
    app: &AppHandle,
    window: &str,
    info: &MonitorInfo,
    rect: Rect,
    region_at: (f64, f64),
    paused: &AtomicBool,
    stop: &AtomicBool,
) {
    let mut video = VideoSettings::default();
    let mut source: Option<ScreenPointer> = None;
    let mut read_at: Option<Instant> = None;
    let mut shown: Option<Arc<Sprite>> = None;
    let mut hidden = false;
    let mut last = None;
    while !stop.load(Ordering::SeqCst) {
        if read_at.is_none_or(|t| t.elapsed() >= RELOAD) {
            read_at = Some(Instant::now());
            if let Some(next) = video_settings()
                && (source.is_none() || next != video)
            {
                video = next;
                source = ScreenPointer::new(info, rect, &video);
                shown = None;
            }
        }
        let pointer = source.as_mut().map(|s| s.sample()).unwrap_or_default();
        // 질문 창이 떠 있으면 대신 그린 커서가 움직이지 않으므로 원래 커서를 써야 한다.
        let paused = paused.load(Ordering::SeqCst) || kcapture_platform::is_asking();
        let drawn = pointer.position.zip(pointer.cursor).filter(|_| !paused);
        let at = drawn.as_ref().map(|&((x, y), _)| {
            (
                region_at.0 + f64::from(x) / info.scale,
                region_at.1 + f64::from(y) / info.scale,
            )
        });
        let picture = drawn.and_then(|(_, sprite)| {
            let changed = shown.as_ref().is_none_or(|old| **old != *sprite);
            shown = Some(Arc::clone(&sprite));
            changed.then(|| Picture {
                width: sprite.width,
                height: sprite.height,
                hot: sprite.hot,
                data: sprite.data.clone(),
            })
        });
        // 그리는 동안에만 원래 커서를 숨긴다. 다시 보이게 되었을 수 있어 그리는 동안은 계속 부른다.
        if at.is_some() || hidden {
            hidden = at.is_some();
            kcapture_platform::set_cursor_hidden(hidden);
        }
        if at != last || picture.is_some() || pointer.clicked {
            last = at;
            let live = Live {
                at,
                picture,
                scale: info.scale,
                clicked: pointer.clicked,
            };
            if let Err(e) = app.emit_to(window, "record-cursor-live", live) {
                eprintln!("화면에 커서를 보여 주지 못했습니다: {e}");
                break;
            }
        }
        thread::sleep(TICK);
    }
    if hidden {
        kcapture_platform::set_cursor_hidden(false);
    }
}
