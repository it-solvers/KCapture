//! 장치마다 다른 형식의 소리를 녹음 형식(48kHz, 왼쪽·오른쪽 번갈아)으로 바꾼다.

use crate::RATE;

/// 이어지는 조각의 표본 속도를 [`RATE`]로 바꾼다. 앞뒤 두 표본 사이를 직선으로 잇는다.
#[derive(Default)]
pub(crate) struct Resampler {
    /// 바꾸고 있는 입력의 표본 속도.
    rate: u32,
    /// 다음에 만들 표본의 위치. 지난 조각의 마지막 표본이 0, 이번 조각의 첫 표본이 1이다.
    at: f64,
    last: [f32; 2],
}

impl Resampler {
    /// `input`(왼쪽, 오른쪽)을 녹음 형식의 표본으로 바꾼다.
    pub(crate) fn convert(&mut self, rate: u32, input: &[[f32; 2]]) -> Vec<i16> {
        let sample = |value: f32| (value.clamp(-1.0, 1.0) * f32::from(i16::MAX)).round() as i16;
        let pair = |frame: [f32; 2]| [sample(frame[0]), sample(frame[1])];
        if rate == RATE {
            return input.iter().flat_map(|&f| pair(f)).collect();
        }
        if rate != self.rate {
            // 처음이거나 장치가 바뀌었으면 이번 조각의 첫 표본부터 만든다.
            *self = Self {
                rate,
                at: 1.0,
                last: [0.0; 2],
            };
        }
        let step = f64::from(rate) / f64::from(RATE);
        let end = input.len() as f64;
        let mut out = Vec::new();
        while self.at <= end {
            let index = self.at.floor() as usize;
            let part = (self.at - index as f64) as f32;
            let from = if index == 0 {
                self.last
            } else {
                input[index - 1]
            };
            let to = input.get(index).copied().unwrap_or(from);
            let mix = |channel: usize| from[channel] + (to[channel] - from[channel]) * part;
            // 다음 조각의 표본이 있어야 하는 위치는 남겨 둔다.
            if index == input.len() && part > 0.0 {
                break;
            }
            out.extend(pair([mix(0), mix(1)]));
            self.at += step;
        }
        if let Some(&last) = input.last() {
            self.last = last;
            self.at -= end;
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_rate_is_only_reformatted() {
        let mut resampler = Resampler::default();
        assert_eq!(
            resampler.convert(RATE, &[[1.0, -1.0], [0.0, 2.0]]),
            [32767, -32767, 0, 32767]
        );
    }

    #[test]
    fn other_rates_keep_the_length_across_pieces() {
        for rate in [16_000, 24_000, 44_100, 96_000] {
            let mut resampler = Resampler::default();
            let piece = vec![[0.5, 0.5]; rate as usize / 100];
            // 0.01초 조각 100개는 1초다.
            let made: usize = (0..100)
                .map(|_| resampler.convert(rate, &piece).len() / 2)
                .sum();
            assert!(made.abs_diff(RATE as usize) <= 3, "{rate}: {made}");
        }
    }

    #[test]
    fn fills_between_two_samples() {
        let mut resampler = Resampler::default();
        let out = resampler.convert(24_000, &[[0.0, 0.0], [1.0, 1.0]]);
        assert_eq!(out, [0, 0, 16384, 16384, 32767, 32767]);
    }
}
