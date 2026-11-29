//! 소리 판정과 WAV 저장.

use std::io::{self, Write};
use std::path::Path;

/// 신호의 RMS(제곱평균제곱근) 크기.
pub fn rms(samples: &[f32]) -> f64 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum: f64 = samples.iter().map(|&s| f64::from(s).powi(2)).sum();
    (sum / samples.len() as f64).sqrt()
}

/// 전체 에너지 중 `freq` 성분이 차지하는 비율(0~1, 괴르첼 알고리즘).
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
    2.0 * (s1 * s1 + s2 * s2 - coeff * s1 * s2) / (n * energy)
}

/// 0.1초 조각 가운데 `freq`가 90% 이상인 조각의 비율.
pub fn coverage(samples: &[f32], sample_rate: f64, freq: f64) -> f64 {
    let block = (sample_rate / 10.0) as usize;
    let blocks: Vec<&[f32]> = samples.chunks_exact(block.max(1)).collect();
    if blocks.is_empty() {
        return 0.0;
    }
    let hit = blocks
        .iter()
        .filter(|b| tone_ratio(b, sample_rate, freq) >= 0.9)
        .count();
    hit as f64 / blocks.len() as f64
}

/// 한 채널 32비트 실수 WAV로 저장한다.
pub fn save_wav(path: &Path, samples: &[f32], rate: u32) -> io::Result<()> {
    let data = samples.len() as u32 * 4;
    let mut out = io::BufWriter::new(std::fs::File::create(path)?);
    out.write_all(b"RIFF")?;
    out.write_all(&(36 + data).to_le_bytes())?;
    out.write_all(b"WAVEfmt ")?;
    out.write_all(&16u32.to_le_bytes())?;
    out.write_all(&3u16.to_le_bytes())?;
    out.write_all(&1u16.to_le_bytes())?;
    out.write_all(&rate.to_le_bytes())?;
    out.write_all(&(rate * 4).to_le_bytes())?;
    out.write_all(&4u16.to_le_bytes())?;
    out.write_all(&32u16.to_le_bytes())?;
    out.write_all(b"data")?;
    out.write_all(&data.to_le_bytes())?;
    for s in samples {
        out.write_all(&s.to_le_bytes())?;
    }
    out.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_the_tone_only() {
        let sine: Vec<f32> = (0..48_000)
            .map(|i| (std::f64::consts::TAU * 997.0 * f64::from(i) / 48_000.0).sin() as f32)
            .collect();
        assert!(tone_ratio(&sine, 48_000.0, 997.0) > 0.99);
        assert!(tone_ratio(&sine, 48_000.0, 440.0) < 0.01);
        assert!(coverage(&sine, 48_000.0, 997.0) > 0.99);
    }
}
