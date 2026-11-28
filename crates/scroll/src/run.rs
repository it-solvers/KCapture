//! 화면을 차례로 받아 이어 붙이는 반복. 화면을 어디서 받는지와 언제 끝낼지는 부르는 쪽이 정한다.

use std::io::Write;
use std::time::{Duration, Instant};

use kcapture_core::Frame;

use crate::{Options, Outcome, StitchError, Stitched, Stitcher};

/// 새 화면을 기다리는 한 번의 시간. 이 간격으로 끝낼지 묻는다.
const WAIT: Duration = Duration::from_millis(100);

/// 지금까지의 진행.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Status {
    /// 지금 끝낼 때의 결과 높이.
    pub height: u32,
    /// 방금 넣은 화면의 결과. 새 화면이 없었으면 `None`.
    pub outcome: Option<Outcome>,
    /// 마지막으로 행을 붙인 뒤 지난 시간. 아직 붙인 적이 없으면 `None`.
    pub idle: Option<Duration>,
    /// 시작한 뒤 지난 시간.
    pub elapsed: Duration,
}

/// 다음에 할 일.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Control {
    /// 계속한다.
    Continue,
    /// 지금까지의 결과로 끝낸다.
    Finish,
    /// 버린다.
    Cancel,
    /// 최대 높이를 바꾸고 계속한다.
    SetMaxHeight(u32),
}

/// 끝난 결과.
#[derive(Debug)]
pub enum End<W> {
    /// 이어 붙인 결과.
    Done(Stitched<W>),
    /// 취소했다.
    Cancelled,
}

/// 반복 중의 오류.
#[derive(Debug, thiserror::Error)]
pub enum RunError<E: std::error::Error + 'static> {
    /// 화면 수집 실패.
    #[error(transparent)]
    Source(E),
    /// 이어 붙이기 실패.
    #[error(transparent)]
    Stitch(#[from] StitchError),
    /// 첫 화면이 오지 않았다.
    #[error("화면을 받지 못했습니다. 다시 시도하세요.")]
    NoFirstFrame,
}

/// 받은 화면 하나.
#[derive(Debug)]
pub struct Shot {
    /// 화면.
    pub frame: Frame,
    /// 스크롤하는 중에 받았으면 참. 거짓이면 제자리 갱신에만 쓴다.
    pub scrolling: bool,
}

/// `next`에서 화면을 받아 이어 붙인다. 화면을 받을 때와 기다리다 시간이 지날 때마다
/// `control`에게 진행을 알리고 다음 할 일을 묻는다. 첫 화면은 `first_timeout`까지 기다린다.
pub fn run<W: Write, E: std::error::Error + 'static>(
    mut next: impl FnMut(Duration) -> Result<Option<Shot>, E>,
    options: Options,
    output: W,
    first_timeout: Duration,
    mut control: impl FnMut(&Status) -> Control,
) -> Result<End<W>, RunError<E>> {
    let first = next(first_timeout)
        .map_err(RunError::Source)?
        .ok_or(RunError::NoFirstFrame)?;
    let mut stitcher = Stitcher::new(first.frame, options, output)?;
    let started = Instant::now();
    let mut appended_at: Option<Instant> = None;
    loop {
        let outcome = match next(WAIT).map_err(RunError::Source)? {
            Some(Shot {
                frame,
                scrolling: true,
            }) => Some(stitcher.push(frame)?),
            Some(Shot {
                frame,
                scrolling: false,
            }) => {
                stitcher.refresh(frame)?;
                None
            }
            None => None,
        };
        if matches!(
            outcome,
            Some(Outcome::Appended { .. } | Outcome::MaxHeight { rows: 1.. })
        ) {
            appended_at = Some(Instant::now());
        }
        let status = Status {
            height: stitcher.height(),
            outcome,
            idle: appended_at.map(|at| at.elapsed()),
            elapsed: started.elapsed(),
        };
        match control(&status) {
            Control::Continue => {}
            Control::Finish => return Ok(End::Done(stitcher.finish()?)),
            Control::Cancel => return Ok(End::Cancelled),
            Control::SetMaxHeight(max_height) => stitcher.set_max_height(max_height),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::convert::Infallible;

    use kcapture_core::PixelFormat;

    use super::*;

    /// 행마다 다른 색의 화면. `offset`행부터 100행이 보인다.
    fn screen(offset: usize) -> Frame {
        let data = (offset..offset + 100)
            .flat_map(|y| [[y as u8, (y / 3) as u8, 9, 255]; 4].concat())
            .collect();
        Frame::new(4, 100, PixelFormat::Bgra8, Duration::ZERO, data).unwrap()
    }

    fn options() -> Options {
        Options {
            fixed_top: None,
            fixed_bottom: None,
            max_height: 1000,
        }
    }

    #[test]
    fn finishes_when_asked_and_can_cancel() {
        for cancel in [false, true] {
            // 스크롤 중이 아닐 때 받은 움직인 화면(150)은 붙이지 않는다.
            let mut frames = [(0, true), (40, true), (90, true), (150, false)]
                .map(|(offset, scrolling)| Shot {
                    frame: screen(offset),
                    scrolling,
                })
                .into_iter()
                .enumerate();
            let end = run(
                |_| Ok::<_, Infallible>(frames.next().map(|(_, shot)| shot)),
                options(),
                Vec::new(),
                Duration::ZERO,
                {
                    let mut calls = 0;
                    move |_: &Status| {
                        calls += 1;
                        match calls {
                            1..=3 => Control::Continue,
                            _ if cancel => Control::Cancel,
                            _ => Control::Finish,
                        }
                    }
                },
            )
            .unwrap();
            match end {
                End::Done(result) => assert!(!cancel && result.height == 190),
                End::Cancelled => assert!(cancel),
            }
        }
    }

    #[test]
    fn missing_first_frame_is_an_error() {
        let result = run(
            |_| Ok::<_, Infallible>(None),
            options(),
            Vec::new(),
            Duration::ZERO,
            |_| Control::Finish,
        );
        assert!(matches!(result, Err(RunError::NoFirstFrame)));
    }
}
