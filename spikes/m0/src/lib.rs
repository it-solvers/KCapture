//! M0 시험 코드가 함께 쓰는 판정 함수.

pub mod input;
pub mod panel;
pub mod ripple;
pub mod sck;

/// 시험용 도구의 공통 결과 타입.
pub type Res<T> = Result<T, Box<dyn std::error::Error>>;

/// 신호의 RMS(제곱평균제곱근) 크기를 돌려준다.
pub fn rms(samples: &[f32]) -> f64 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum: f64 = samples.iter().map(|&s| f64::from(s).powi(2)).sum();
    (sum / samples.len() as f64).sqrt()
}

/// 전체 에너지 중 `freq` 성분이 차지하는 비율(0~1)을 괴르첼 알고리즘으로 구한다.
pub fn tone_ratio(samples: &[f32], sample_rate: f64, freq: f64) -> f64 {
    let n = samples.len() as f64;
    let energy: f64 = samples.iter().map(|&s| f64::from(s).powi(2)).sum();
    if energy == 0.0 {
        return 0.0;
    }
    let coeff = 2.0 * (std::f64::consts::TAU * freq / sample_rate).cos();
    let (mut s1, mut s2) = (0.0_f64, 0.0_f64);
    for &x in samples {
        let s0 = f64::from(x) + coeff * s1 - s2;
        s2 = s1;
        s1 = s0;
    }
    let power = s1 * s1 + s2 * s2 - coeff * s1 * s2;
    2.0 * power / (n * energy)
}

/// 블록 단위로 [`tone_ratio`]를 구해 `threshold` 이상인 블록의 비율을 돌려준다.
pub fn tone_coverage(
    samples: &[f32],
    sample_rate: f64,
    freq: f64,
    block: usize,
    threshold: f64,
) -> f64 {
    let blocks: Vec<&[f32]> = samples.chunks_exact(block.max(1)).collect();
    if blocks.is_empty() {
        return 0.0;
    }
    let hit = blocks
        .iter()
        .filter(|b| tone_ratio(b, sample_rate, freq) >= threshold)
        .count();
    hit as f64 / blocks.len() as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(freq: f64, len: usize) -> Vec<f32> {
        (0..len)
            .map(|i| (std::f64::consts::TAU * freq * i as f64 / 48_000.0).sin() as f32)
            .collect()
    }

    #[test]
    fn detects_matching_tone() {
        assert!(tone_ratio(&sine(997.0, 48_000), 48_000.0, 997.0) > 0.99);
    }

    #[test]
    fn rejects_other_tone_and_silence() {
        assert!(tone_ratio(&sine(440.0, 48_000), 48_000.0, 997.0) < 0.01);
        assert_eq!(tone_ratio(&[0.0; 100], 48_000.0, 997.0), 0.0);
        assert_eq!(rms(&[]), 0.0);
    }

    #[test]
    fn coverage_counts_silent_half() {
        let mut s = sine(997.0, 24_000);
        s.extend(vec![0.0; 24_000]);
        let c = tone_coverage(&s, 48_000.0, 997.0, 4_800, 0.9);
        assert!((c - 0.5).abs() < 1e-9);
    }
}
