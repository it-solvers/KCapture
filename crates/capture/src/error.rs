use kcapture_core::MonitorId;

/// 화면 수집 오류.
#[derive(Debug, thiserror::Error)]
pub enum CaptureError {
    /// 지원하지 않는 기능.
    #[error(transparent)]
    Unsupported(#[from] kcapture_core::Error),
    /// 화면 녹화 권한이 없다.
    #[error(
        "화면 녹화 권한이 없습니다. 시스템 설정 > 개인정보 보호 및 보안 > 화면 및 시스템 오디오 녹음에서 이 프로그램(터미널에서 실행하면 터미널 앱)을 허용한 뒤 다시 실행하세요."
    )]
    PermissionDenied,
    /// 해당 모니터가 없다.
    #[error("모니터를 찾을 수 없습니다(식별 번호 {}). 모니터 연결을 확인하세요.", .0.0)]
    MonitorNotFound(MonitorId),
    /// 선택 영역이 비었거나 화면 밖이다.
    #[error("선택 영역이 화면을 벗어났거나 비어 있습니다. 영역을 다시 고르세요.")]
    InvalidRegion,
    /// OS 호출 실패.
    #[error("화면을 캡처하지 못했습니다. 다시 시도하세요. 원인: {0}")]
    Failed(String),
}
