use std::io::{self, Write};

use kcapture_core::{Frame, PixelFormat};

use crate::overlap::{Body, changed_in_place, find_shift};

/// 자동 감지한 고정 영역이 차지할 수 있는 최대 비율의 역수(높이의 1/3).
const MAX_FIXED_DIVISOR: usize = 3;

/// 이어 붙이기 설정.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Options {
    /// 위쪽 고정 영역 높이. `None`이면 자동 감지한다.
    pub fixed_top: Option<u32>,
    /// 아래쪽 고정 영역 높이. `None`이면 자동 감지한다.
    pub fixed_bottom: Option<u32>,
    /// 결과의 최대 높이.
    pub max_height: u32,
}

/// 화면 한 장을 넣은 결과.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// 새로 나타난 행을 이어 붙였다.
    Appended {
        /// 붙인 행 수.
        rows: u32,
    },
    /// 화면이 바뀌지 않았다.
    Unchanged,
    /// 위로 되돌아갔다. 붙이지 않는다.
    ScrolledBack,
    /// 겹치는 부분을 찾지 못했다.
    NoOverlap {
        /// 연속 실패 횟수.
        failures: u32,
    },
    /// 최대 높이에 닿았다. 더 붙이려면 [`Stitcher::set_max_height`]로 늘린다.
    MaxHeight {
        /// 이번에 붙인 행 수.
        rows: u32,
    },
}

/// 이어 붙이기 오류.
#[derive(Debug, thiserror::Error)]
pub enum StitchError {
    /// 첫 화면과 크기가 다르다.
    #[error("화면 크기가 바뀌었습니다. 스크롤 캡처를 다시 시작하세요.")]
    SizeChanged,
    /// 화면이 비어 있다.
    #[error("캡처할 영역이 비어 있습니다")]
    Empty,
    /// 임시 저장 실패.
    #[error("이어 붙인 결과를 저장하지 못했습니다. 남은 저장 공간을 확인하세요: {0}")]
    Write(#[from] io::Error),
}

/// 이어 붙인 결과. `output`에는 위에서부터의 BGRA 행이 담겨 있다.
#[derive(Debug)]
pub struct Stitched<W> {
    /// 가로 픽셀.
    pub width: u32,
    /// 세로 픽셀.
    pub height: u32,
    /// 행 데이터를 받은 곳.
    pub output: W,
}

/// 고정 영역을 정한 뒤의 상태.
#[derive(Debug, Clone, Copy)]
struct Fixed {
    top: usize,
    bottom: usize,
}

/// 화면을 차례로 받아 이어 붙인다. 결과 행은 `W`에 바로 써서 메모리를 적게 쓴다.
///
/// 행은 화면 위로 사라질 때 그 시점의 가장 새 화면에서 쓴다. 늦게 나타나는 그림이
/// 빈 채로 남지 않게 하기 위해서다.
#[derive(Debug)]
pub struct Stitcher<W: Write> {
    output: W,
    options: Options,
    /// 가장 최근에 위치를 확인한 화면. 본문은 아직 쓰지 않았다.
    last: Frame,
    /// 처음 움직임이 있을 때 정한다.
    fixed: Option<Fixed>,
    /// `output`에 쓴 행 수.
    written: usize,
    /// 최대 높이 때문에 `last`의 본문에서 일부만 이미 쓴 행 수.
    partial: usize,
    last_shift: Option<usize>,
    failures: u32,
}

impl<W: Write> Stitcher<W> {
    /// 첫 화면으로 시작한다.
    pub fn new(first: Frame, options: Options, output: W) -> Result<Self, StitchError> {
        if first.width() == 0 || first.height() == 0 {
            return Err(StitchError::Empty);
        }
        match first.format() {
            PixelFormat::Bgra8 => {}
        }
        Ok(Self {
            output,
            options,
            last: first,
            fixed: None,
            written: 0,
            partial: 0,
            last_shift: None,
            failures: 0,
        })
    }

    /// 지금 끝낼 때의 결과 높이.
    pub fn height(&self) -> u32 {
        let height = self.last.height() as usize;
        let rows = match self.fixed {
            Some(fixed) => self.written + (height - fixed.top - self.partial),
            None => height,
        };
        u32::try_from(rows)
            .unwrap_or(u32::MAX)
            .min(self.options.max_height)
    }

    /// 최대 높이를 바꾼다.
    pub fn set_max_height(&mut self, max_height: u32) {
        self.options.max_height = max_height;
    }

    /// 다음 화면을 넣는다.
    pub fn push(&mut self, frame: Frame) -> Result<Outcome, StitchError> {
        if (frame.width(), frame.height()) != (self.last.width(), self.last.height()) {
            return Err(StitchError::SizeChanged);
        }
        if frame.data() == self.last.data() {
            return Ok(Outcome::Unchanged);
        }
        let row = self.row_bytes();
        let height = frame.height() as usize;
        let fixed = self
            .fixed
            .unwrap_or_else(|| self.detect_fixed(self.last.data(), frame.data()));
        let body = fixed.top..height - fixed.bottom;
        let bytes = body.start * row..body.end * row;
        let before = Body::new(&self.last.data()[bytes.clone()], row);
        let after = Body::new(&frame.data()[bytes.clone()], row);
        if self.last.data()[bytes.clone()] == frame.data()[bytes] {
            return Ok(Outcome::Unchanged);
        }

        let Some(shift) = find_shift(&before, &after, self.last_shift) else {
            if find_shift(&after, &before, None).is_some() {
                self.failures = 0;
                return Ok(Outcome::ScrolledBack);
            }
            if changed_in_place(&before, &after) {
                // 그림이 늦게 나타난 경우 등. 가장 새 화면을 기준으로 삼는다.
                self.last = frame;
                self.failures = 0;
                return Ok(Outcome::Unchanged);
            }
            self.failures = self.failures.saturating_add(1);
            return Ok(Outcome::NoOverlap {
                failures: self.failures,
            });
        };

        let previous = self.height();
        let limit = self.options.max_height as usize;
        let room = limit.saturating_sub(fixed.bottom);
        // 첫 움직임이면 위쪽 고정 영역을 먼저 쓴다.
        if self.fixed.is_none() {
            let rows = fixed.top.min(room);
            self.output.write_all(&self.last.data()[..rows * row])?;
            self.written = rows;
            self.fixed = Some(fixed);
        }
        // 화면 위로 사라지는 행을 쓴다. 앞서 일부를 쓴 행은 다시 쓰지 않는다.
        let leaving = shift.saturating_sub(self.partial);
        if leaving == 0 {
            return Ok(Outcome::ScrolledBack);
        }
        let rows = leaving.min(room.saturating_sub(self.written));
        let start = body.start + self.partial;
        self.output
            .write_all(&self.last.data()[start * row..(start + rows) * row])?;
        self.written += rows;
        if rows < leaving {
            // 높이를 늘리면 남은 행부터 이어진다.
            self.partial += rows;
        } else {
            self.last = frame;
            self.partial = 0;
            self.last_shift = Some(shift);
        }
        self.failures = 0;
        let full = rows < leaving || self.written + body.len() > room;
        let appended = self.height().saturating_sub(previous);
        Ok(if full {
            Outcome::MaxHeight { rows: appended }
        } else {
            Outcome::Appended { rows: appended }
        })
    }

    /// 스크롤하지 않는 동안 받은 화면. 제자리에서 내용만 바뀌었으면(그림이 늦게 나타난
    /// 경우 등) 기준 화면을 바꾸고, 위치가 움직였으면 붙이지도 바꾸지도 않는다.
    pub fn refresh(&mut self, frame: Frame) -> Result<(), StitchError> {
        if (frame.width(), frame.height()) != (self.last.width(), self.last.height()) {
            return Err(StitchError::SizeChanged);
        }
        let row = self.row_bytes();
        let height = frame.height() as usize;
        let (top, bottom) = self.fixed.map_or((0, 0), |f| (f.top, f.bottom));
        let bytes = top * row..(height - bottom) * row;
        let before = Body::new(&self.last.data()[bytes.clone()], row);
        let after = Body::new(&frame.data()[bytes], row);
        let moved = find_shift(&before, &after, None).is_some()
            || find_shift(&after, &before, None).is_some();
        if !moved && changed_in_place(&before, &after) {
            self.last = frame;
        }
        Ok(())
    }

    /// 아래쪽 고정 영역을 붙이고 끝낸다.
    pub fn finish(mut self) -> Result<Stitched<W>, StitchError> {
        let row = self.row_bytes();
        let height = self.last.height() as usize;
        let limit = self.options.max_height as usize;
        match self.fixed {
            // 아직 쓰지 않은 본문을 쓰고 아래쪽 고정 영역을 붙인다.
            Some(fixed) => {
                let from = fixed.top + self.partial;
                let body = (height - fixed.bottom - from)
                    .min(limit.saturating_sub(self.written + fixed.bottom));
                self.output
                    .write_all(&self.last.data()[from * row..(from + body) * row])?;
                self.written += body;
                let bottom = fixed.bottom.min(limit.saturating_sub(self.written));
                let start = height - fixed.bottom;
                self.output
                    .write_all(&self.last.data()[start * row..(start + bottom) * row])?;
                self.written += bottom;
            }
            // 한 번도 움직이지 않았으면 마지막 화면이 결과다.
            None => {
                let rows = height.min(limit);
                self.output.write_all(&self.last.data()[..rows * row])?;
                self.written = rows;
            }
        }
        self.output.flush()?;
        Ok(Stitched {
            width: self.last.width(),
            height: u32::try_from(self.written).unwrap_or(u32::MAX),
            output: self.output,
        })
    }

    fn row_bytes(&self) -> usize {
        self.last.width() as usize * self.last.format().bytes_per_pixel() as usize
    }

    /// 두 화면에서 같은 자리에 그대로인 위·아래 행 수를 센다. 직접 입력한 값이 있으면 그것을 쓴다.
    ///
    /// 움직이지 않은 것처럼 보이는 빈 여백이 함께 세어져도 결과는 같다. 그 행들은 다음 화면이나
    /// 마지막 아래 영역에서 채워진다.
    fn detect_fixed(&self, before: &[u8], after: &[u8]) -> Fixed {
        let row = self.row_bytes();
        let height = self.last.height() as usize;
        let limit = height / MAX_FIXED_DIVISOR;
        let pairs = || before.chunks_exact(row).zip(after.chunks_exact(row));
        let same_top = || pairs().take(limit).take_while(|(a, b)| a == b).count();
        let same_bottom = || {
            pairs()
                .rev()
                .take(limit)
                .take_while(|(a, b)| a == b)
                .count()
        };
        let manual = |value: u32| (value as usize).min(height.saturating_sub(1) / 2);
        Fixed {
            top: self.options.fixed_top.map_or_else(same_top, manual),
            bottom: self.options.fixed_bottom.map_or_else(same_bottom, manual),
        }
    }
}
