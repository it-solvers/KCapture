/// 기능 크레이트가 함께 쓰는 오류.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// 이 환경에서 지원하지 않는 기능. 패니크 대신 이 오류를 돌려준다.
    #[error("지원하지 않는 기능입니다: {0}")]
    Unsupported(&'static str),
    /// 픽셀 데이터 길이가 가로·세로 크기와 맞지 않는다.
    #[error("프레임 데이터 길이가 맞지 않습니다: 필요 {expected}바이트, 실제 {actual}바이트")]
    FrameSize {
        /// 크기로 계산한 바이트 수.
        expected: u64,
        /// 받은 바이트 수.
        actual: u64,
    },
}
