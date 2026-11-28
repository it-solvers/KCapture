//! 고를 수 있는 커서 모양을 그림으로 만든다. 설정 화면의 미리 보기(`ui/cursor-pick.js`)와
//! 같은 좌표를 쓴다.

use kcapture_core::settings::{CursorColor, CursorShape};

use crate::Sprite;

/// 화살표의 꼭짓점. 첫 점이 가리키는 점이다. 크기 1배일 때 1이 화면 좌표 1이다.
const ARROW: [(f64, f64); 7] = [
    (3.0, 2.0),
    (17.0, 10.5),
    (10.8, 12.1),
    (14.4, 18.3),
    (11.8, 19.8),
    (8.2, 13.5),
    (4.6, 18.0),
];
/// 가리키는 점.
const HOT: (f64, f64) = ARROW[0];
/// 테두리 두께.
const EDGE: f64 = 1.5;
/// 강조 원의 반지름과 불투명도.
const HALO: (f64, f64) = (17.0, 0.3);
/// 동그라미의 반지름과 속의 불투명도.
const DOT: (f64, f64) = (7.0, 0.85);
/// 한 픽셀을 가로세로 몇 칸으로 나눠 재는지. 가장자리를 부드럽게 한다.
const SAMPLES: u32 = 4;

/// 색의 (파랑, 초록, 빨강)과 잘 보이는 테두리 색.
fn colors(color: CursorColor) -> ([f64; 3], [f64; 3]) {
    const WHITE: [f64; 3] = [255.0; 3];
    const BLACK: [f64; 3] = [17.0; 3];
    match color {
        CursorColor::Black => (BLACK, WHITE),
        CursorColor::White => (WHITE, BLACK),
        CursorColor::Yellow => ([21.0, 204.0, 250.0], BLACK),
        CursorColor::Red => ([68.0, 68.0, 239.0], WHITE),
        CursorColor::Blue => ([235.0, 99.0, 37.0], WHITE),
    }
}

/// 점에서 선분까지의 거리.
fn to_segment(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let along = ((p.0 - a.0) * dx + (p.1 - a.1) * dy) / (dx * dx + dy * dy);
    let along = along.clamp(0.0, 1.0);
    (p.0 - a.0 - along * dx).hypot(p.1 - a.1 - along * dy)
}

/// 화살표 가장자리까지의 거리. 안쪽이면 음수다.
fn arrow_distance(p: (f64, f64)) -> f64 {
    let mut inside = false;
    let mut nearest = f64::MAX;
    for (i, &a) in ARROW.iter().enumerate() {
        let b = ARROW[(i + 1) % ARROW.len()];
        nearest = nearest.min(to_segment(p, a, b));
        if (a.1 > p.1) != (b.1 > p.1) && p.0 < a.0 + (p.1 - a.1) / (b.1 - a.1) * (b.0 - a.0) {
            inside = !inside;
        }
    }
    if inside { -nearest } else { nearest }
}

/// 아래 색 위에 `color`를 불투명도 `alpha`로 올린다. 색에는 불투명도가 곱해져 있다.
fn over(under: [f64; 4], color: [f64; 3], alpha: f64) -> [f64; 4] {
    let keep = 1.0 - alpha;
    [
        color[0] * alpha + under[0] * keep,
        color[1] * alpha + under[1] * keep,
        color[2] * alpha + under[2] * keep,
        alpha + under[3] * keep,
    ]
}

/// 모양 위의 한 점의 색.
fn point(shape: CursorShape, color: CursorColor, p: (f64, f64)) -> [f64; 4] {
    let (fill, edge) = colors(color);
    let from_hot = (p.0 - HOT.0).hypot(p.1 - HOT.1);
    let mut pixel = [0.0; 4];
    if shape == CursorShape::Halo && from_hot <= HALO.0 {
        pixel = over(pixel, fill, HALO.1);
    }
    let (distance, opacity) = if shape == CursorShape::Dot {
        (from_hot - DOT.0, DOT.1)
    } else {
        (arrow_distance(p), 1.0)
    };
    if distance.abs() <= EDGE / 2.0 {
        over(pixel, edge, 1.0)
    } else if distance < 0.0 {
        over(pixel, fill, opacity)
    } else {
        pixel
    }
}

/// `shape` 모양의 커서 그림. `pixels_per_unit`은 모양 좌표 1에 해당하는 픽셀 수다.
///
/// [`CursorShape::System`]은 OS의 커서를 쓰므로 여기서 만들지 않고 `None`이다.
pub fn shape_sprite(
    shape: CursorShape,
    color: CursorColor,
    pixels_per_unit: f64,
) -> Option<Sprite> {
    // 그림이 차지하는 범위(모양 좌표).
    let (low, high) = match shape {
        CursorShape::System => return None,
        CursorShape::Arrow => ((2.0, 1.0), (19.0, 21.0)),
        CursorShape::Halo => ((-15.0, -16.0), (21.0, 21.0)),
        CursorShape::Dot => ((-5.0, -6.0), (11.0, 10.0)),
    };
    let scale = pixels_per_unit.clamp(0.5, 16.0);
    let size = |from: f64, to: f64| ((to - from) * scale).ceil() as u32;
    let (width, height) = (size(low.0, high.0), size(low.1, high.1));
    let mut data = Vec::with_capacity(width as usize * height as usize * 4);
    let step = 1.0 / f64::from(SAMPLES);
    for y in 0..height {
        for x in 0..width {
            let mut sum = [0.0; 4];
            for sy in 0..SAMPLES {
                for sx in 0..SAMPLES {
                    let at = |pixel: u32, sample: u32, start: f64| {
                        start + (f64::from(pixel) + (f64::from(sample) + 0.5) * step) / scale
                    };
                    let one = point(shape, color, (at(x, sx, low.0), at(y, sy, low.1)));
                    for (total, value) in sum.iter_mut().zip(one) {
                        *total += value;
                    }
                }
            }
            let count = f64::from(SAMPLES * SAMPLES);
            let [b, g, r, a] = sum.map(|v| v / count);
            let alpha = (a * 255.0).round() as u8;
            // 반올림 오차로 색이 불투명도를 넘지 않게 한다.
            data.extend([b, g, r].map(|v| (v.round() as u8).min(alpha)));
            data.push(alpha);
        }
    }
    let hot = |at: f64, start: f64| ((at - start) * scale).round() as u32;
    Some(Sprite {
        width,
        height,
        hot: (hot(HOT.0, low.0), hot(HOT.1, low.1)),
        data,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixel(sprite: &Sprite, x: u32, y: u32) -> [u8; 4] {
        let start = ((y * sprite.width + x) * 4) as usize;
        [0, 1, 2, 3].map(|i| sprite.data[start + i])
    }

    #[test]
    fn system_shape_comes_from_the_os() {
        assert!(shape_sprite(CursorShape::System, CursorColor::Red, 4.0).is_none());
    }

    #[test]
    fn arrow_is_filled_with_the_color_and_clear_outside() {
        let sprite = shape_sprite(CursorShape::Arrow, CursorColor::Yellow, 4.0)
            .unwrap_or_else(|| panic!("화살표 그림이 없습니다"));
        assert_eq!(sprite.data.len() as u32, sprite.width * sprite.height * 4);
        assert_eq!(sprite.hot, (4, 4));
        // (8, 10)은 화살표 속, 오른쪽 아래 모서리는 바깥이다.
        assert_eq!(pixel(&sprite, 24, 36), [21, 204, 250, 255]);
        assert_eq!(pixel(&sprite, sprite.width - 1, sprite.height - 1), [0; 4]);
    }

    #[test]
    fn bigger_scale_makes_a_bigger_cursor_and_colors_stay_premultiplied() {
        for shape in [CursorShape::Arrow, CursorShape::Halo, CursorShape::Dot] {
            let small = shape_sprite(shape, CursorColor::White, 2.0);
            let big = shape_sprite(shape, CursorColor::White, 6.0);
            let (Some(small), Some(big)) = (small, big) else {
                panic!("{shape:?} 그림이 없습니다");
            };
            assert!(big.width > small.width && big.hot.0 > small.hot.0);
            assert!(
                big.data
                    .chunks(4)
                    .all(|p| p[..3].iter().all(|&c| c <= p[3]))
            );
            assert!(big.hot.0 < big.width && big.hot.1 < big.height);
        }
    }
}
