//! 녹화 중에 저장 공간, 화면 연결, 절전·잠금을 지켜본다.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use kcapture_platform::{DisplayState, display_state, free_space, screen_unavailable};

/// 녹화를 시작할 수 있는 최소 남은 공간.
const NEEDED_TO_START: u64 = 1024 * 1024 * 1024;
/// 녹화 중에 남겨 두는 공간. 끝낼 때 임시 파일만큼이 더 필요하다.
const KEPT_FREE: u64 = 500 * 1024 * 1024;
/// 확인하는 간격.
const INTERVAL: Duration = Duration::from_secs(2);

/// 지켜보다 발견한 일.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// 그때까지를 저장하고 끝낸다.
    Stop(String),
    /// 일시정지한다.
    Pause(String),
}

fn megabytes(bytes: u64) -> u64 {
    bytes / (1024 * 1024)
}

/// 시작하기에 저장 공간이 모자라면 안내 글을 돌려준다.
pub fn not_enough_to_start(folder: &Path) -> Option<String> {
    shortage_to_start(free_space(folder)?)
}

fn shortage_to_start(free: u64) -> Option<String> {
    (free < NEEDED_TO_START).then(|| {
        format!(
            "저장 공간이 부족해 녹화를 시작할 수 없습니다. 남은 공간은 {}MB이고, {}MB가 필요합니다",
            megabytes(free),
            megabytes(NEEDED_TO_START)
        )
    })
}

fn shortage_while_recording(free: u64, temp: u64) -> Option<String> {
    (free < KEPT_FREE.saturating_add(temp)).then(|| {
        format!(
            "저장 공간이 부족해 녹화를 멈췄습니다. 남은 공간은 {}MB입니다",
            megabytes(free)
        )
    })
}

/// 녹화 하나를 지켜본다.
pub struct Watch {
    display: u32,
    first: Option<DisplayState>,
    temp: PathBuf,
    checked: Instant,
    away: bool,
}

impl Watch {
    /// `display` 화면을 `temp`에 녹화하기 시작할 때 만든다.
    pub fn new(display: u32, temp: PathBuf) -> Self {
        Self {
            display,
            first: display_state(display),
            temp,
            checked: Instant::now(),
            away: false,
        }
    }

    /// 간격이 지났으면 확인한다.
    pub fn check(&mut self) -> Option<Problem> {
        if self.checked.elapsed() < INTERVAL {
            return None;
        }
        self.checked = Instant::now();
        // 잠금·절전은 화면 상태보다 먼저 본다. 꺼진 화면은 상태가 달라 보일 수 있다.
        if screen_unavailable(self.display) {
            let first_time = !self.away;
            self.away = true;
            return first_time.then(|| {
                Problem::Pause("화면이 잠기거나 꺼져 녹화를 일시정지했습니다".to_owned())
            });
        }
        self.away = false;
        if self.first.is_some() && display_state(self.display) != self.first {
            return Some(Problem::Stop(
                "모니터 연결이나 해상도가 바뀌어 녹화를 멈췄습니다".to_owned(),
            ));
        }
        let written = std::fs::metadata(&self.temp).map_or(0, |m| m.len());
        free_space(&self.temp)
            .and_then(|free| shortage_while_recording(free, written))
            .map(Problem::Stop)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_room_for_finishing_the_file() {
        const GB: u64 = 1024 * 1024 * 1024;
        assert!(shortage_to_start(2 * GB).is_none());
        assert!(
            shortage_to_start(GB - 1)
                .unwrap_or_default()
                .contains("1023MB")
        );
        assert!(shortage_while_recording(2 * GB, GB).is_none());
        // 임시 파일이 커지면 마무리에 필요한 공간도 늘어난다.
        assert!(shortage_while_recording(GB, GB).is_some());
        assert!(shortage_while_recording(KEPT_FREE - 1, 0).is_some());
    }
}
