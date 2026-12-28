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

/// X11의 자원 문자열에 있는 `Xft.dpi`(96이 1배)에서 화면 배율을 구한다. GTK(창 도구)가 정수 배율만
/// 쓰므로 정수로 맞춘다. 값이 없으면 1이다.
pub fn scale_from_resources(resources: &str) -> f64 {
    resources
        .lines()
        .find_map(|line| line.strip_prefix("Xft.dpi:")?.trim().parse::<f64>().ok())
        .map_or(1.0, |dpi| (dpi / 96.0).floor().clamp(1.0, 4.0))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_whole_number_scale() {
        assert_eq!(
            scale_from_resources("Xcursor.size:\t24\nXft.dpi:\t192\n"),
            2.0
        );
        assert_eq!(scale_from_resources("Xft.dpi: 120"), 1.0);
        assert_eq!(scale_from_resources(""), 1.0);
    }
}
