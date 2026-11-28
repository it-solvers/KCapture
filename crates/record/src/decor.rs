//! 장면에 마우스 커서와 클릭 효과를 그려 넣는다. 원래 픽셀은 보관했다가 되돌려,
//! 화면이 바뀌지 않는 동안 같은 장면을 다시 쓸 수 있게 한다.

use std::sync::Arc;
use std::time::Duration;

/// 클릭 원이 퍼지는 시간.
const RIPPLE_TIME: Duration = Duration::from_millis(500);
/// 클릭 원의 색(파랑, 초록, 빨강).
const RIPPLE_COLOR: [u8; 3] = [68, 68, 239];

/// 커서 그림. 파랑, 초록, 빨강, 투명도 순서이며 색에는 투명도가 곱해져 있다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sprite {
    /// 가로 픽셀 수.
    pub width: u32,
    /// 세로 픽셀 수.
    pub height: u32,
    /// 그림 안에서 실제로 가리키는 점.
    pub hot: (u32, u32),
    /// 픽셀 데이터(위에서 아래로, `width × height × 4`바이트).
    pub data: Vec<u8>,
}

/// 한 순간의 마우스 상태. 좌표는 녹화하는 장면의 픽셀 기준이다.
#[derive(Debug, Clone, Default)]
pub struct Pointer {
    /// 가리키는 점. 장면 밖이어도 된다.
    pub position: Option<(i32, i32)>,
    /// 그릴 커서. 커서를 넣지 않으면 `None`.
    pub cursor: Option<Arc<Sprite>>,
    /// 지난번 이후에 장면 안에서 클릭했고 효과를 넣어야 한다.
    pub clicked: bool,
}

/// 마우스 상태를 알려 주는 곳.
pub trait PointerSource: Send {
    /// 지금 상태. 장면을 넣을 때마다 부른다.
    fn sample(&mut self) -> Pointer;
}

/// 클릭 원의 크기(장면 픽셀).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RippleSize {
    /// 처음 반지름.
    pub from: f64,
    /// 마지막 반지름.
    pub to: f64,
}

struct Ripple {
    center: (i32, i32),
    started: Duration,
}

/// 덮어쓴 사각형의 원래 픽셀.
struct Patch {
    left: usize,
    top: usize,
    width: usize,
    pixels: Vec<u8>,
}

pub(crate) struct Decorator {
    source: Box<dyn PointerSource>,
    size: RippleSize,
    ripples: Vec<Ripple>,
}

/// 장면 데이터와 크기.
struct Canvas<'a> {
    data: &'a mut [u8],
    width: usize,
    height: usize,
}

impl Canvas<'_> {
    /// `left, top`에서 시작하는 사각형 중 장면 안의 부분을 보관하고, 점마다 `paint`를 부른다.
    fn paint(
        &mut self,
        (left, top): (i64, i64),
        (width, height): (i64, i64),
        patches: &mut Vec<Patch>,
        paint: impl Fn(&mut [u8], i64, i64),
    ) {
        let clamp = |v: i64, max: usize| usize::try_from(v.max(0)).map_or(max, |v| v.min(max));
        let (x0, x1) = (clamp(left, self.width), clamp(left + width, self.width));
        let (y0, y1) = (clamp(top, self.height), clamp(top + height, self.height));
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let mut pixels = Vec::with_capacity((x1 - x0) * (y1 - y0) * 4);
        for y in y0..y1 {
            let start = (y * self.width + x0) * 4;
            let row = &mut self.data[start..start + (x1 - x0) * 4];
            pixels.extend_from_slice(row);
            for (x, pixel) in (x0..x1).zip(row.as_chunks_mut::<4>().0) {
                paint(pixel, x as i64 - left, y as i64 - top);
            }
        }
        patches.push(Patch {
            left: x0,
            top: y0,
            width: x1 - x0,
            pixels,
        });
    }
}

/// 그린 것을 지울 때 필요한 값.
pub(crate) struct Drawn(Vec<Patch>);

impl Decorator {
    pub(crate) fn new(source: Box<dyn PointerSource>, size: RippleSize) -> Self {
        Self {
            source,
            size,
            ripples: Vec::new(),
        }
    }

    /// 일시정지 동안의 클릭은 버린다.
    pub(crate) fn skip(&mut self) {
        let _ = self.source.sample();
        self.ripples.clear();
    }

    /// 녹화 시간 `now`의 장면에 그린다.
    pub(crate) fn draw(
        &mut self,
        data: &mut [u8],
        (width, height): (u32, u32),
        now: Duration,
    ) -> Drawn {
        let pointer = self.source.sample();
        if pointer.clicked
            && let Some(center) = pointer.position
        {
            self.ripples.push(Ripple {
                center,
                started: now,
            });
        }
        self.ripples
            .retain(|r| now.saturating_sub(r.started) < RIPPLE_TIME);
        let mut canvas = Canvas {
            data,
            width: width as usize,
            height: height as usize,
        };
        let mut patches = Vec::new();
        for ripple in &self.ripples {
            let age = now.saturating_sub(ripple.started).as_secs_f64() / RIPPLE_TIME.as_secs_f64();
            draw_ripple(&mut canvas, ripple.center, self.size, age, &mut patches);
        }
        // 커서는 클릭 원 위에 그린다.
        if let (Some(at), Some(sprite)) = (pointer.position, &pointer.cursor) {
            draw_sprite(&mut canvas, at, sprite, &mut patches);
        }
        Drawn(patches)
    }
}

impl Drawn {
    /// 장면을 그리기 전으로 되돌린다.
    pub(crate) fn restore(self, data: &mut [u8], width: u32) {
        // 겹친 부분이 있으므로 나중에 그린 것부터 되돌린다.
        for patch in self.0.into_iter().rev() {
            let bytes = patch.width * 4;
            for (row, saved) in patch.pixels.chunks_exact(bytes).enumerate() {
                let start = ((patch.top + row) * width as usize + patch.left) * 4;
                data[start..start + bytes].copy_from_slice(saved);
            }
        }
    }
}

/// 투명도 `alpha`(0~1)로 색을 덧칠한다.
fn blend(pixel: &mut [u8], color: [u8; 3], alpha: f64) {
    for (value, new) in pixel.iter_mut().zip(color) {
        *value = (f64::from(*value) * (1.0 - alpha) + f64::from(new) * alpha).round() as u8;
    }
}

/// 퍼지면서 옅어지는 테두리 원과 옅은 속.
fn draw_ripple(
    canvas: &mut Canvas<'_>,
    center: (i32, i32),
    size: RippleSize,
    age: f64,
    patches: &mut Vec<Patch>,
) {
    let radius = size.from + (size.to - size.from) * age;
    let thickness = (size.to * 0.14).max(2.0);
    let fade = (1.0 - age).clamp(0.0, 1.0);
    let reach = (radius + thickness).ceil() as i64;
    let corner = (i64::from(center.0) - reach, i64::from(center.1) - reach);
    canvas.paint(
        corner,
        (reach * 2 + 1, reach * 2 + 1),
        patches,
        |pixel, x, y| {
            let distance = (((x - reach).pow(2) + (y - reach).pow(2)) as f64).sqrt();
            // 가장자리 한 픽셀은 부드럽게 한다.
            let ring = (thickness / 2.0 - (distance - radius).abs() + 0.5).clamp(0.0, 1.0);
            let inside = (radius - distance + 0.5).clamp(0.0, 1.0);
            let alpha = (ring * 0.95).max(inside * 0.28) * fade;
            if alpha > 0.0 {
                blend(pixel, RIPPLE_COLOR, alpha);
            }
        },
    );
}

fn draw_sprite(canvas: &mut Canvas<'_>, at: (i32, i32), sprite: &Sprite, patches: &mut Vec<Patch>) {
    let (width, height) = (sprite.width as usize, sprite.height as usize);
    if sprite.data.len() < width * height * 4 {
        return;
    }
    let corner = (
        i64::from(at.0) - i64::from(sprite.hot.0),
        i64::from(at.1) - i64::from(sprite.hot.1),
    );
    canvas.paint(
        corner,
        (i64::from(sprite.width), i64::from(sprite.height)),
        patches,
        |pixel, x, y| {
            let start = (y as usize * width + x as usize) * 4;
            let source = &sprite.data[start..start + 4];
            let keep = u16::from(255 - source[3]);
            for (value, &add) in pixel.iter_mut().zip(source).take(3) {
                // 색에 투명도가 이미 곱해져 있다.
                let under = (u16::from(*value) * keep + 127) / 255;
                *value = add.saturating_add(under as u8);
            }
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Script(Vec<Pointer>);

    impl PointerSource for Script {
        fn sample(&mut self) -> Pointer {
            if self.0.is_empty() {
                Pointer::default()
            } else {
                self.0.remove(0)
            }
        }
    }

    const SIZE: RippleSize = RippleSize {
        from: 3.0,
        to: 10.0,
    };

    fn dot() -> Arc<Sprite> {
        // 2×2: 불투명 흰색, 투명, 반투명 검정, 투명.
        let data = [[255; 4], [0; 4], [0, 0, 0, 128], [0; 4]].concat();
        Arc::new(Sprite {
            width: 2,
            height: 2,
            hot: (0, 0),
            data,
        })
    }

    fn at(frame: &[u8], width: usize, x: usize, y: usize) -> [u8; 4] {
        let start = (y * width + x) * 4;
        [0, 1, 2, 3].map(|i| frame[start + i])
    }

    #[test]
    fn cursor_is_blended_and_removed_again() {
        let pointer = Pointer {
            position: Some((5, 4)),
            cursor: Some(dot()),
            clicked: false,
        };
        let mut decorator = Decorator::new(Box::new(Script(vec![pointer])), SIZE);
        let original = [100, 150, 200, 255].repeat(16 * 12);
        let mut frame = original.clone();
        let drawn = decorator.draw(&mut frame, (16, 12), Duration::ZERO);
        assert_eq!(at(&frame, 16, 5, 4), [255, 255, 255, 255]);
        assert_eq!(at(&frame, 16, 6, 4), [100, 150, 200, 255]);
        assert_eq!(at(&frame, 16, 5, 5), [50, 75, 100, 255]);
        drawn.restore(&mut frame, 16);
        assert_eq!(frame, original);
    }

    #[test]
    fn click_ring_spreads_then_disappears() {
        let click = Pointer {
            position: Some((20, 20)),
            cursor: None,
            clicked: true,
        };
        let still = Pointer::default();
        let mut decorator = Decorator::new(Box::new(Script(vec![click, still])), SIZE);
        let original = vec![255; 40 * 40 * 4];
        let mut frame = original.clone();
        let first = decorator.draw(&mut frame, (40, 40), Duration::ZERO);
        // 처음에는 가운데 근처만 붉다.
        assert!(at(&frame, 40, 23, 20)[0] < 150);
        assert_eq!(at(&frame, 40, 29, 20), [255; 4]);
        first.restore(&mut frame, 40);
        assert_eq!(frame, original);
        let later = decorator.draw(&mut frame, (40, 40), Duration::from_millis(400));
        assert!(at(&frame, 40, 29, 20)[0] < 240);
        later.restore(&mut frame, 40);
        decorator
            .draw(&mut frame, (40, 40), Duration::from_millis(600))
            .restore(&mut frame, 40);
        assert_eq!(frame, original);
    }

    #[test]
    fn outside_the_frame_is_clipped() {
        for position in [(-1, -1), (15, 11), (-500, 3), (3, 500)] {
            let pointer = Pointer {
                position: Some(position),
                cursor: Some(dot()),
                clicked: true,
            };
            let mut decorator = Decorator::new(Box::new(Script(vec![pointer])), SIZE);
            let original = vec![9; 16 * 12 * 4];
            let mut frame = original.clone();
            let drawn = decorator.draw(&mut frame, (16, 12), Duration::ZERO);
            drawn.restore(&mut frame, 16);
            assert_eq!(frame, original, "{position:?}");
        }
    }
}
