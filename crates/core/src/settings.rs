//! 로컬 TOML 파일에 저장하는 설정. 기본값은 화면 설계서의 설정 화면을 따른다.

use std::path::{Path, PathBuf};
use std::{fs, io};

use serde::{Deserialize, Serialize};

mod change;
mod paths;

pub use change::{HotkeyTarget, SettingChange};
pub use paths::{default_config_path, default_save_dir};

/// 설정을 읽거나 저장할 때의 오류.
#[derive(Debug, thiserror::Error)]
pub enum SettingsError {
    /// 사용자 폴더 위치를 알 수 없다.
    #[error("사용자 폴더 위치를 알 수 없습니다(환경 변수 {0})")]
    NoUserDir(&'static str),
    /// 파일 읽기·쓰기 실패.
    #[error("설정 파일을 읽거나 쓸 수 없습니다: {path}: {source}")]
    Io {
        /// 대상 경로.
        path: PathBuf,
        /// 원인.
        source: io::Error,
    },
    /// TOML 형식이 잘못되었다.
    #[error("설정 파일 형식이 잘못되었습니다: {path}: {source}")]
    Parse {
        /// 대상 경로.
        path: PathBuf,
        /// 원인.
        source: Box<toml::de::Error>,
    },
    /// 설정을 TOML로 바꿀 수 없다.
    #[error("설정을 저장 형식으로 바꿀 수 없습니다: {0}")]
    Serialize(#[from] toml::ser::Error),
    /// 값이 허용 범위를 벗어났다.
    #[error("설정 값이 잘못되었습니다: {0}")]
    Invalid(&'static str),
}

/// 전체 설정.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// 처음 실행 안내를 어디까지 보았는지.
    pub onboarding: Onboarding,
    /// 저장 관련 설정.
    pub save: SaveSettings,
    /// 단축키 설정.
    pub hotkeys: HotkeySettings,
    /// 영상 녹화 설정.
    pub video: VideoSettings,
    /// 스크롤 캡처 설정.
    pub scroll: ScrollSettings,
    /// 고정 크기 캡처의 프리셋 목록.
    pub presets: Vec<SizePreset>,
    /// 고정 크기 캡처에서 마지막으로 쓴 크기.
    pub fixed_size: SizePreset,
}

impl Default for Settings {
    fn default() -> Self {
        let preset = |width, height| SizePreset { width, height };
        Self {
            onboarding: Onboarding::default(),
            save: SaveSettings::default(),
            hotkeys: HotkeySettings::default(),
            video: VideoSettings::default(),
            scroll: ScrollSettings::default(),
            presets: vec![preset(1280, 720), preset(1920, 1080), preset(800, 600)],
            fixed_size: preset(1280, 720),
        }
    }
}

/// 처음 실행 안내의 진행 상태. 앱을 다시 시작해도 이어서 보여 준다.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Onboarding {
    /// 설정 안내(저장 위치·단축키)를 보여 준다.
    #[default]
    Welcome,
    /// 권한 안내를 보여 준다.
    Permission,
    /// 화면 안내 투어를 보여 준다.
    Tour,
    /// 끝났다.
    Done,
}

/// 스크린샷 파일 형식.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ImageFormat {
    /// PNG.
    #[default]
    Png,
    /// JPEG.
    Jpeg,
}

/// 저장 관련 설정.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SaveSettings {
    /// 저장 폴더. 없으면 [`default_save_dir`]를 쓴다.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder: Option<PathBuf>,
    /// 파일명 규칙.
    pub file_name_pattern: String,
    /// 스크린샷 형식.
    pub image_format: ImageFormat,
    /// JPEG 화질(1~100).
    pub jpeg_quality: u8,
    /// 캡처 후 클립보드에 복사할지 여부.
    pub copy_to_clipboard: bool,
    /// 저장 후 알림을 표시할지 여부.
    pub notify_after_save: bool,
}

impl Default for SaveSettings {
    fn default() -> Self {
        Self {
            folder: None,
            file_name_pattern: "{종류}_{날짜}_{시간}".to_owned(),
            image_format: ImageFormat::Png,
            jpeg_quality: 90,
            copy_to_clipboard: true,
            notify_after_save: true,
        }
    }
}

/// 단축키 설정. 값은 `Alt+Shift+1` 형식이며 macOS의 `Alt`는 Option 키다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HotkeySettings {
    /// 영역 선택 캡처.
    pub region_capture: String,
    /// 전체 화면 캡처.
    pub full_screen_capture: String,
    /// 고정 크기 캡처.
    pub fixed_size_capture: String,
    /// 스크롤 캡처 시작·끝내기.
    pub scroll_capture: String,
    /// 영상 녹화 시작·정지.
    pub record: String,
    /// 녹화 일시정지·계속.
    pub pause_record: String,
    /// 캡처 목록 열기.
    pub open_library: String,
}

impl Default for HotkeySettings {
    fn default() -> Self {
        let key = |n: u8| format!("Alt+Shift+{n}");
        Self {
            region_capture: key(1),
            full_screen_capture: key(2),
            fixed_size_capture: key(3),
            scroll_capture: key(4),
            record: key(5),
            pause_record: key(6),
            open_library: "Alt+Shift+L".to_owned(),
        }
    }
}

/// 프레임 속도(초당 장면 수). 파일에는 15, 30, 60 중 하나의 숫자로 적는다.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "u32", into = "u32")]
pub enum FrameRate {
    /// 15.
    Fps15,
    /// 30.
    #[default]
    Fps30,
    /// 60.
    Fps60,
}

impl TryFrom<u32> for FrameRate {
    type Error = &'static str;

    fn try_from(value: u32) -> Result<Self, Self::Error> {
        match value {
            15 => Ok(Self::Fps15),
            30 => Ok(Self::Fps30),
            60 => Ok(Self::Fps60),
            _ => Err("프레임 속도는 15, 30, 60 중 하나여야 합니다"),
        }
    }
}

impl From<FrameRate> for u32 {
    fn from(value: FrameRate) -> Self {
        match value {
            FrameRate::Fps15 => 15,
            FrameRate::Fps30 => 30,
            FrameRate::Fps60 => 60,
        }
    }
}

/// 영상 화질. 실제 화질 값은 녹화 크레이트가 정한다.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VideoQuality {
    /// 낮음.
    Low,
    /// 보통.
    #[default]
    Medium,
    /// 높음.
    High,
}

/// 영상에 그릴 커서 모양.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CursorShape {
    /// OS의 커서 모양 그대로. 상황에 따라 바뀌며 색은 바꾸지 않는다.
    #[default]
    System,
    /// 화살표.
    Arrow,
    /// 화살표와 둘레의 강조 원.
    Halo,
    /// 동그라미.
    Dot,
}

/// 커서 색. [`CursorShape::System`]에는 적용하지 않는다.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CursorColor {
    /// 검정.
    Black,
    /// 흰색.
    White,
    /// 노랑.
    #[default]
    Yellow,
    /// 빨강.
    Red,
    /// 파랑.
    Blue,
}

/// 커서 크기의 허용 범위(백분율).
pub const CURSOR_SIZES: std::ops::RangeInclusive<u32> = 100..=400;

/// 영상 녹화 설정.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct VideoSettings {
    /// 프레임 속도.
    pub frame_rate: FrameRate,
    /// 화질.
    pub quality: VideoQuality,
    /// 시스템 소리 녹음 여부.
    pub system_audio: bool,
    /// 소리 장치 이름. 없으면 기본 장치를 쓴다.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio_device: Option<String>,
    /// 마이크 녹음 여부.
    pub microphone: bool,
    /// 마우스 커서 포함 여부.
    pub show_cursor: bool,
    /// 클릭 효과 표시 여부.
    pub show_clicks: bool,
    /// 커서 모양.
    pub cursor_shape: CursorShape,
    /// 커서 색.
    pub cursor_color: CursorColor,
    /// 커서 크기(OS 커서에 대한 백분율).
    pub cursor_size: u32,
    /// "녹화 시작"을 누른 뒤 5초를 세고 녹화할지 여부.
    pub countdown: bool,
}

impl Default for VideoSettings {
    fn default() -> Self {
        Self {
            frame_rate: FrameRate::default(),
            quality: VideoQuality::default(),
            system_audio: true,
            audio_device: None,
            microphone: false,
            show_cursor: true,
            show_clicks: true,
            cursor_shape: CursorShape::default(),
            cursor_color: CursorColor::default(),
            cursor_size: 200,
            countdown: true,
        }
    }
}

/// 스크롤 방식.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScrollMode {
    /// 자동을 먼저 시도하고, 안 되면 수동으로 바꾼다.
    #[default]
    Auto,
    /// 수동만 쓴다.
    Manual,
}

/// 스크롤 캡처 설정.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScrollSettings {
    /// 스크롤 방식.
    pub mode: ScrollMode,
    /// 결과 이미지의 최대 높이(픽셀).
    pub max_height: u32,
    /// 위쪽 고정 영역 높이(픽셀). 없으면 자동 감지한다.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fixed_top: Option<u32>,
    /// 아래쪽 고정 영역 높이(픽셀). 없으면 자동 감지한다.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fixed_bottom: Option<u32>,
    /// 화면이 멈출 때까지 최대 대기 시간(초).
    pub settle_timeout_secs: u32,
}

impl Default for ScrollSettings {
    fn default() -> Self {
        Self {
            mode: ScrollMode::Auto,
            max_height: 30_000,
            fixed_top: None,
            fixed_bottom: None,
            settle_timeout_secs: 2,
        }
    }
}

/// 고정 크기 프리셋(물리 픽셀).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SizePreset {
    /// 가로.
    pub width: u32,
    /// 세로.
    pub height: u32,
}

impl Settings {
    /// 파일에서 설정을 읽는다.
    ///
    /// 파일이 없으면 기본값을 돌려주고, 빠진 항목은 기본값으로 채운다.
    /// 파일이 깨졌으면 오류를 돌려주며 파일은 건드리지 않는다.
    pub fn load(path: &Path) -> Result<Self, SettingsError> {
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(source) => return Err(io_error(path, source)),
        };
        let settings: Self = toml::from_str(&text).map_err(|source| SettingsError::Parse {
            path: path.to_owned(),
            source: Box::new(source),
        })?;
        settings.validate()?;
        Ok(settings)
    }

    /// 설정을 파일에 저장한다. 임시 파일에 쓴 뒤 이름을 바꿔 기존 파일이 반쯤 쓰이지 않게 한다.
    pub fn save(&self, path: &Path) -> Result<(), SettingsError> {
        self.validate()?;
        let text = toml::to_string_pretty(self)?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| io_error(parent, e))?;
        }
        let temp = path.with_extension("toml.tmp");
        fs::write(&temp, text).map_err(|e| io_error(&temp, e))?;
        fs::rename(&temp, path).map_err(|e| io_error(path, e))
    }

    /// 값이 허용 범위 안인지 확인한다.
    pub fn validate(&self) -> Result<(), SettingsError> {
        if !(1..=100).contains(&self.save.jpeg_quality) {
            return Err(SettingsError::Invalid("JPEG 화질은 1~100이어야 합니다"));
        }
        if self.save.file_name_pattern.trim().is_empty() {
            return Err(SettingsError::Invalid("파일명 규칙을 입력하세요"));
        }
        if !CURSOR_SIZES.contains(&self.video.cursor_size) {
            return Err(SettingsError::Invalid("커서 크기는 100~400%여야 합니다"));
        }
        if self.scroll.settle_timeout_secs == 0 {
            return Err(SettingsError::Invalid(
                "최대 대기 시간은 1초 이상이어야 합니다",
            ));
        }
        if self.scroll.max_height == 0 {
            return Err(SettingsError::Invalid("최대 높이는 1 이상이어야 합니다"));
        }
        let sizes = self.presets.iter().chain([&self.fixed_size]);
        if sizes.into_iter().any(|p| p.width == 0 || p.height == 0) {
            return Err(SettingsError::Invalid(
                "고정 크기와 프리셋 크기는 1 이상이어야 합니다",
            ));
        }
        Ok(())
    }
}

fn io_error(path: &Path, source: io::Error) -> SettingsError {
    SettingsError::Io {
        path: path.to_owned(),
        source,
    }
}

#[cfg(test)]
mod tests;
