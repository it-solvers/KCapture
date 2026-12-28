//! 컴퓨터 소리와 마이크 수집(F8). 압축하지 않은 16비트 스테레오(48kHz) 조각을 받는다.
//!
//! 조각마다 처음 표본이 녹음된 시각을 붙여, 영상과 같은 단조 시계로 맞출 수 있게 한다.

use std::time::Instant;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(any(target_os = "macos", windows, test))]
mod resample;
#[cfg(windows)]
mod windows;

/// 1초의 표본 수(채널마다).
pub const RATE: u32 = 48_000;
/// 채널 수. 표본은 왼쪽·오른쪽이 번갈아 놓인다.
pub const CHANNELS: u16 = 2;

/// 녹음한 소리 한 조각.
#[derive(Debug, Clone)]
pub struct Chunk {
    /// 첫 표본이 녹음된 시각.
    pub start: Instant,
    /// 왼쪽·오른쪽이 번갈아 놓인 표본.
    pub samples: Vec<i16>,
}

/// 소리를 받지 못했을 때의 오류.
#[derive(Debug, thiserror::Error)]
pub enum AudioError {
    /// 이 운영체제에서는 아직 지원하지 않는다.
    #[error("이 운영체제에서는 소리 녹음을 아직 지원하지 않습니다")]
    Unsupported,
    /// 수집을 시작하지 못했거나 도중에 끊겼다.
    #[error("소리를 가져오지 못했습니다: {0}")]
    Failed(String),
}

/// 계속 녹음하는 소리. 버리면 녹음이 끝난다.
pub trait AudioSource: Send {
    /// 지난번 이후에 녹음한 조각을 순서대로 가져온다. 기다리지 않는다.
    ///
    /// 녹음이 끊겼으면 남은 조각을 모두 준 다음 오류를 돌려준다.
    fn drain(&mut self) -> Result<Vec<Chunk>, AudioError>;
}

/// 컴퓨터에서 나는 소리를 녹음하기 시작한다. 이 프로그램이 내는 소리는 넣지 않는다.
#[cfg(target_os = "macos")]
pub fn system_audio() -> Result<Box<dyn AudioSource>, AudioError> {
    macos::start()
}

/// 컴퓨터 소리를 녹음하기 시작한다. 기본 출력 장치로 나가는 소리를 되받는다(루프백).
#[cfg(windows)]
pub fn system_audio() -> Result<Box<dyn AudioSource>, AudioError> {
    windows::start_system()
}

/// 윈도우 설정에서 고른 기본 마이크를 녹음하기 시작한다.
#[cfg(windows)]
pub fn microphone() -> Result<Box<dyn AudioSource>, AudioError> {
    windows::start_microphone()
}

/// 마이크를 녹음할 수 있는지 여부.
#[cfg(windows)]
pub fn microphone_supported() -> bool {
    true
}

/// 시스템 설정에서 고른 기본 마이크를 녹음하기 시작한다. 마이크 권한이 필요하다.
#[cfg(target_os = "macos")]
pub fn microphone() -> Result<Box<dyn AudioSource>, AudioError> {
    macos::start_microphone()
}

/// 마이크를 녹음할 수 있는 운영체제 판인지 여부(macOS 15 이상).
#[cfg(target_os = "macos")]
pub fn microphone_supported() -> bool {
    macos::microphone_supported()
}

/// 마이크. 이 운영체제에서는 아직 지원하지 않는다.
#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
pub fn microphone() -> Result<Box<dyn AudioSource>, AudioError> {
    Err(AudioError::Unsupported)
}

/// 마이크 지원 여부. 이 운영체제에서는 아직 지원하지 않는다.
#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
pub fn microphone_supported() -> bool {
    false
}

/// 컴퓨터 소리. 이 운영체제에서는 아직 지원하지 않는다.
#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
pub fn system_audio() -> Result<Box<dyn AudioSource>, AudioError> {
    Err(AudioError::Unsupported)
}

/// 컴퓨터 소리를 녹음하기 시작한다. 기본 출력 장치의 되받기(monitor)를 읽는다.
#[cfg(target_os = "linux")]
pub fn system_audio() -> Result<Box<dyn AudioSource>, AudioError> {
    linux::start_system()
}

/// 설정에서 고른 기본 마이크를 녹음하기 시작한다.
#[cfg(target_os = "linux")]
pub fn microphone() -> Result<Box<dyn AudioSource>, AudioError> {
    linux::start_microphone()
}

/// 마이크를 녹음할 수 있는지 여부.
#[cfg(target_os = "linux")]
pub fn microphone_supported() -> bool {
    true
}
