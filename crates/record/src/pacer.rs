//! 일시정지를 뺀 녹화 시간에 맞춰, 지금까지 넣었어야 할 장면 수를 센다.

use std::time::{Duration, Instant};

pub(crate) struct Pacer {
    fps: u32,
    /// 일시정지 전까지 쌓인 녹화 시간.
    before: Duration,
    /// 녹화 중이면 이번 구간을 시작한 시각.
    since: Option<Instant>,
    taken: u64,
}

impl Pacer {
    pub(crate) fn new(fps: u32, now: Instant) -> Self {
        Self {
            fps: fps.max(1),
            before: Duration::ZERO,
            since: Some(now),
            taken: 0,
        }
    }

    pub(crate) fn pause(&mut self, now: Instant) {
        self.before = self.elapsed(now);
        self.since = None;
    }

    pub(crate) fn resume(&mut self, now: Instant) {
        if self.since.is_none() {
            self.since = Some(now);
        }
    }

    pub(crate) fn is_paused(&self) -> bool {
        self.since.is_none()
    }

    /// 일시정지를 뺀 녹화 시간.
    pub(crate) fn elapsed(&self, now: Instant) -> Duration {
        self.before
            + self
                .since
                .map_or(Duration::ZERO, |since| now.saturating_duration_since(since))
    }

    /// 녹화 중이면 (이번 구간을 시작한 시각, 그 전까지 녹화한 시간).
    pub(crate) fn segment(&self) -> Option<(Instant, Duration)> {
        self.since.map(|since| (since, self.before))
    }

    /// 지금 넣어야 하는 장면 수. 넣은 것으로 센다. 첫 장면은 시작하자마자 넣는다.
    pub(crate) fn take(&mut self, now: Instant) -> u64 {
        let frames = self.elapsed(now).as_nanos() * u128::from(self.fps) / 1_000_000_000;
        let target = u64::try_from(frames).unwrap_or(u64::MAX).saturating_add(1);
        let due = target.saturating_sub(self.taken);
        self.taken += due;
        due
    }

    /// 다음 장면까지 남은 시간.
    pub(crate) fn wait(&self, now: Instant) -> Duration {
        let nanos = u128::from(self.taken) * 1_000_000_000;
        let next = nanos.div_ceil(u128::from(self.fps));
        let next = Duration::from_nanos(u64::try_from(next).unwrap_or(u64::MAX));
        next.saturating_sub(self.elapsed(now))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(start: Instant, millis: u64) -> Instant {
        start + Duration::from_millis(millis)
    }

    #[test]
    fn counts_frames_by_elapsed_time() {
        let start = Instant::now();
        let mut pacer = Pacer::new(10, start);
        assert_eq!(pacer.take(start), 1);
        assert_eq!(pacer.take(at(start, 50)), 0);
        assert_eq!(pacer.wait(at(start, 50)), Duration::from_millis(50));
        assert_eq!(pacer.take(at(start, 100)), 1);
        // 늦으면 밀린 만큼 한꺼번에 넣어 길이를 맞춘다.
        assert_eq!(pacer.take(at(start, 450)), 3);
        assert_eq!(pacer.take(at(start, 1000)), 6);
    }

    #[test]
    fn paused_time_is_left_out() {
        let start = Instant::now();
        let mut pacer = Pacer::new(10, start);
        assert_eq!(pacer.take(at(start, 200)), 3);
        pacer.pause(at(start, 250));
        assert!(pacer.is_paused());
        assert_eq!(pacer.take(at(start, 5000)), 0);
        pacer.resume(at(start, 5000));
        assert_eq!(pacer.elapsed(at(start, 5050)), Duration::from_millis(300));
        assert_eq!(pacer.take(at(start, 5050)), 1);
    }
}
