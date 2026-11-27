use crate::MonitorId;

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
}
