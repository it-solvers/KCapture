use crate::MonitorId;
use crate::selection::{Size, image_to_view};

/// 연결된 모니터 정보.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MonitorInfo {
    /// 식별 번호.
    pub id: MonitorId,
    /// 가로 물리 픽셀.
    pub width: u32,
    /// 세로 물리 픽셀.
    pub height: u32,
    /// 화면 배율.
    pub scale: f64,
    /// 주 모니터 여부.
    pub is_primary: bool,
    /// 컴퓨터에 내장된 화면인지 여부.
    pub is_builtin: bool,
    /// OS 화면 좌표(배율 적용 전)에서 왼쪽 위의 위치. 윈도우는 실제 픽셀 위치를 배율로 나눈 값이다.
    pub origin: (f64, f64),
}

impl MonitorInfo {
    /// OS 화면 좌표(배율 적용 전)에서의 크기. 창을 모니터에 맞출 때 쓴다.
    pub fn logical_size(&self) -> (f64, f64) {
        let size = Size {
            w: self.width,
            h: self.height,
        };
        let view = (
            f64::from(self.width) / self.scale,
            f64::from(self.height) / self.scale,
        );
        image_to_view((self.width, self.height), view, size)
    }
}
