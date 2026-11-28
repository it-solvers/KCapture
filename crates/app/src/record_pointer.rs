//! 녹화 영상에 넣을 마우스 상태를 OS에서 읽는다.

use std::sync::Arc;
use std::time::{Duration, Instant};

use kcapture_core::settings::{CursorShape, VideoSettings};
use kcapture_core::{MonitorInfo, Rect};
use kcapture_platform::{click_count, cursor_image, pointer_position};
use kcapture_record::{Pointer, PointerSource, RippleSize, Sprite, shape_sprite};

/// 클릭 원의 처음과 마지막 반지름(화면 좌표).
const RIPPLE: (f64, f64) = (10.0, 34.0);
/// 커서 모양(화살표, 글자 입력 등)을 다시 읽는 간격.
const SHAPE_REFRESH: Duration = Duration::from_millis(100);

/// 녹화 영역에 맞춘 마우스 상태.
pub struct ScreenPointer {
    /// 모니터 왼쪽 위(화면 좌표).
    origin: (f64, f64),
    /// 화면 좌표 1에 해당하는 픽셀 수.
    scale: f64,
    region: Rect,
    show_cursor: bool,
    show_clicks: bool,
    /// 화면 좌표 1에 해당하는 커서 그림의 픽셀 수.
    cursor_scale: f64,
    /// OS 커서 모양을 따라간다. 아니면 처음에 만든 그림을 계속 쓴다.
    follow_system: bool,
    clicks: u32,
    cursor: Option<Arc<Sprite>>,
    read_at: Option<Instant>,
}

/// 화면 좌표의 점을 녹화 장면의 픽셀 좌표로 바꾼다.
fn to_frame(point: (f64, f64), origin: (f64, f64), scale: f64, region: Rect) -> (i32, i32) {
    let axis = |p: f64, o: f64, start: i32| ((p - o) * scale).round() as i32 - start;
    (
        axis(point.0, origin.0, region.x),
        axis(point.1, origin.1, region.y),
    )
}

impl ScreenPointer {
    /// 설정에서 커서와 클릭 효과를 모두 껐으면 `None`이다.
    pub fn new(info: &MonitorInfo, region: Rect, video: &VideoSettings) -> Option<Self> {
        let cursor_scale = info.scale * f64::from(video.cursor_size) / 100.0;
        let chosen = shape_sprite(video.cursor_shape, video.cursor_color, cursor_scale);
        (video.show_cursor || video.show_clicks).then(|| Self {
            origin: info.origin,
            scale: info.scale,
            region,
            show_cursor: video.show_cursor,
            show_clicks: video.show_clicks,
            cursor_scale,
            follow_system: video.cursor_shape == CursorShape::System,
            clicks: click_count(),
            cursor: chosen.map(Arc::new),
            read_at: None,
        })
    }

    /// 이 화면의 배율에 맞는 클릭 원 크기.
    pub fn ripple_size(&self) -> RippleSize {
        RippleSize {
            from: RIPPLE.0 * self.scale,
            to: RIPPLE.1 * self.scale,
        }
    }

    fn shape(&mut self) -> Option<Arc<Sprite>> {
        if self.follow_system && self.read_at.is_none_or(|t| t.elapsed() >= SHAPE_REFRESH) {
            self.read_at = Some(Instant::now());
            // 읽지 못하면 직전 모양을 계속 쓴다.
            if let Some(image) = cursor_image(self.cursor_scale) {
                self.cursor = Some(Arc::new(Sprite {
                    width: image.width,
                    height: image.height,
                    hot: image.hot,
                    data: image.data,
                }));
            }
        }
        self.cursor.clone()
    }
}

impl PointerSource for ScreenPointer {
    fn sample(&mut self) -> Pointer {
        let position = pointer_position()
            .ok()
            .map(|p| to_frame(p, self.origin, self.scale, self.region));
        let count = click_count();
        let clicked = count != self.clicks;
        self.clicks = count;
        let inside = position.is_some_and(|(x, y)| {
            x >= 0
                && y >= 0
                && i64::from(x) < i64::from(self.region.w)
                && i64::from(y) < i64::from(self.region.h)
        });
        Pointer {
            position,
            // 영역 밖의 커서와 클릭은 넣지 않는다.
            cursor: if self.show_cursor && inside {
                self.shape()
            } else {
                None
            },
            clicked: self.show_clicks && clicked && inside,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screen_points_become_pixels_inside_the_region() {
        let region = Rect {
            x: 200,
            y: 100,
            w: 800,
            h: 600,
        };
        assert_eq!(to_frame((100.0, 50.0), (0.0, 0.0), 2.0, region), (0, 0));
        // 왼쪽에 놓인 모니터는 원점이 음수다.
        assert_eq!(
            to_frame((-1400.0, 80.0), (-1500.0, 0.0), 2.0, region),
            (0, 60)
        );
        assert_eq!(to_frame((0.0, 0.0), (0.0, 0.0), 2.0, region), (-200, -100));
    }
}
