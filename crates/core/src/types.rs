use std::fmt;
use std::time::Duration;

use crate::Error;

/// 사각형. 모든 좌표는 물리 픽셀(배율 적용 후 실제 픽셀) 기준이다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Rect {
    /// 왼쪽 좌표.
    pub x: i32,
    /// 위쪽 좌표.
    pub y: i32,
    /// 가로 길이.
    pub w: u32,
    /// 세로 길이.
    pub h: u32,
}

/// 모니터 식별 번호.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MonitorId(pub u32);

/// 창 식별 번호.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WindowId(pub u32);

/// 캡처 대상.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CaptureTarget {
    /// 모니터 전체.
    Monitor {
        /// 대상 모니터.
        id: MonitorId,
    },
    /// 드래그 또는 고정 크기로 고른 영역.
    Region {
        /// 영역이 놓인 모니터.
        monitor: MonitorId,
        /// 영역 좌표.
        rect: Rect,
    },
    /// 창 하나(선택 기능 F4).
    Window {
        /// 대상 창.
        id: WindowId,
    },
}

/// 픽셀 배열 순서.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PixelFormat {
    /// 파랑, 초록, 빨강, 투명도 순서의 4바이트.
    Bgra8,
}

impl PixelFormat {
    /// 픽셀 하나의 바이트 수.
    pub const fn bytes_per_pixel(self) -> u32 {
        match self {
            Self::Bgra8 => 4,
        }
    }
}

/// 화면 한 장. 행 사이에 여백이 없는 픽셀 데이터를 담는다.
#[derive(Clone, PartialEq, Eq)]
pub struct Frame {
    width: u32,
    height: u32,
    format: PixelFormat,
    timestamp: Duration,
    data: Vec<u8>,
}

impl Frame {
    /// 데이터 길이를 확인하고 프레임을 만든다.
    ///
    /// `timestamp`는 단조 시계로 잰, 수집 시작 시각부터의 경과 시간이다.
    pub fn new(
        width: u32,
        height: u32,
        format: PixelFormat,
        timestamp: Duration,
        data: Vec<u8>,
    ) -> Result<Self, Error> {
        let expected = (u64::from(width) * u64::from(height))
            .saturating_mul(u64::from(format.bytes_per_pixel()));
        let actual = data.len() as u64;
        if expected != actual {
            return Err(Error::FrameSize { expected, actual });
        }
        Ok(Self {
            width,
            height,
            format,
            timestamp,
            data,
        })
    }

    /// 가로 픽셀 수.
    pub fn width(&self) -> u32 {
        self.width
    }

    /// 세로 픽셀 수.
    pub fn height(&self) -> u32 {
        self.height
    }

    /// 픽셀 배열 순서.
    pub fn format(&self) -> PixelFormat {
        self.format
    }

    /// 수집 시작 시각부터의 경과 시간.
    pub fn timestamp(&self) -> Duration {
        self.timestamp
    }

    /// 픽셀 데이터.
    pub fn data(&self) -> &[u8] {
        &self.data
    }

    /// 픽셀 데이터를 고친다. 길이는 바꿀 수 없다.
    pub fn data_mut(&mut self) -> &mut [u8] {
        &mut self.data
    }
}

// 화면 내용이 로그에 남지 않도록 픽셀 데이터는 출력하지 않는다.
impl fmt::Debug for Frame {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Frame")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("format", &self.format)
            .field("timestamp", &self.timestamp)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(len: usize) -> Result<Frame, Error> {
        Frame::new(2, 3, PixelFormat::Bgra8, Duration::ZERO, vec![7; len])
    }

    #[test]
    fn frame_checks_data_length() {
        assert!(frame(24).is_ok());
        assert!(matches!(
            frame(23),
            Err(Error::FrameSize {
                expected: 24,
                actual: 23
            })
        ));
    }

    #[test]
    fn frame_debug_hides_pixels() {
        let text = format!("{:?}", frame(24).unwrap());
        assert!(!text.contains("data"));
        assert!(!text.contains('7'));
    }
}
