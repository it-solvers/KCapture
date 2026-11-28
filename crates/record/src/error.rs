use std::path::PathBuf;

use kcapture_capture::CaptureError;

/// 녹화에서 생기는 오류.
#[derive(Debug, thiserror::Error)]
pub enum RecordError {
    /// FFmpeg 실행 파일이 없다.
    #[error("영상 변환 도구(FFmpeg)를 찾을 수 없습니다")]
    MissingFfmpeg,
    /// FFmpeg가 실패했다.
    #[error("영상을 만들지 못했습니다: {0}")]
    Encoder(String),
    /// 녹화를 시작할 화면을 받지 못했다.
    #[error("화면을 받지 못했습니다. 다시 시도하세요")]
    NoFrame,
    /// 가로나 세로가 영상으로 만들기에 너무 작다.
    #[error("녹화할 영역이 너무 작습니다")]
    TooSmall,
    /// 저장하려는 곳에 이미 파일이 있다.
    #[error("같은 이름의 파일이 이미 있습니다: {0}")]
    AlreadyExists(PathBuf),
    /// 녹화 작업이 예기치 않게 끝났다.
    #[error("녹화 작업이 중단되었습니다")]
    Stopped,
    /// 화면 수집 실패.
    #[error(transparent)]
    Capture(#[from] CaptureError),
    /// 파일 처리 실패.
    #[error("파일을 처리하지 못했습니다: {0}")]
    Io(#[from] std::io::Error),
}
