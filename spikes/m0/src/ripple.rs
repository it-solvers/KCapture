//! 클릭 효과(퍼지는 원)를 BGRA 프레임에 직접 그린다.

/// 원이 보이는 시간(초).
pub const DURATION: f64 = 0.5;

/// (`cx`, `cy`)에 클릭 후 `age`초가 지난 노란 원을 그린다. 범위를 벗어난 부분은 버린다.
pub fn draw(bgra: &mut [u8], width: usize, height: usize, cx: f64, cy: f64, age: f64, scale: f64) {
    if !(0.0..DURATION).contains(&age) || bgra.len() < width * height * 4 {
        return;
    }
    let t = age / DURATION;
    let radius = (10.0 + 30.0 * t) * scale;
    let half = 3.0 * scale;
    let alpha = 1.0 - 0.6 * t;
    let clamp = |v: f64, max: usize| v.max(0.0).min(max as f64) as usize;
    let outer = radius + half;
    for y in clamp(cy - outer, height)..clamp(cy + outer + 1.0, height) {
        for x in clamp(cx - outer, width)..clamp(cx + outer + 1.0, width) {
            let d = (x as f64 - cx).hypot(y as f64 - cy);
            if (d - radius).abs() <= half {
                let p = &mut bgra[(y * width + x) * 4..][..3];
                for (c, target) in p.iter_mut().zip([0.0, 220.0, 255.0]) {
                    *c = (f64::from(*c) * (1.0 - alpha) + target * alpha) as u8;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_ring_not_center() {
        let mut f = vec![0u8; 100 * 100 * 4];
        draw(&mut f, 100, 100, 50.0, 50.0, 0.0, 1.0);
        assert_eq!(f[(50 * 100 + 50) * 4 + 2], 0);
        assert_eq!(f[(50 * 100 + 60) * 4 + 2], 255);
    }

    #[test]
    fn ignores_expired_and_edges() {
        let mut f = vec![0u8; 20 * 20 * 4];
        draw(&mut f, 20, 20, 10.0, 10.0, DURATION, 1.0);
        assert!(f.iter().all(|&v| v == 0));
        draw(&mut f, 20, 20, -5.0, 25.0, 0.1, 2.0);
    }
}
