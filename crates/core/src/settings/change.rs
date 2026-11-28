//! 설정 화면에서 항목 하나를 바꾸는 요청.

use std::path::PathBuf;

use serde::Deserialize;

use super::{
    CursorColor, CursorShape, FrameRate, ImageFormat, Onboarding, ScrollMode, Settings,
    SettingsError, VideoQuality,
};

/// 단축키를 바꿀 기능.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HotkeyTarget {
    /// 영역 선택 캡처.
    RegionCapture,
    /// 전체 화면 캡처.
    FullScreenCapture,
    /// 고정 크기 캡처.
    FixedSizeCapture,
    /// 스크롤 캡처.
    ScrollCapture,
    /// 영상 녹화.
    Record,
    /// 녹화 일시정지.
    PauseRecord,
    /// 캡처 목록 열기.
    OpenLibrary,
}

/// 설정 항목 하나의 새 값. `{"key": "...", "value": ...}` 형식으로 받는다.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "key", content = "value", rename_all = "snake_case")]
pub enum SettingChange {
    /// 처음 실행 안내의 진행 상태.
    Onboarding(Onboarding),
    /// 저장 폴더.
    Folder(PathBuf),
    /// 파일명 규칙.
    FileNamePattern(String),
    /// 스크린샷 형식.
    ImageFormat(ImageFormat),
    /// JPEG 화질.
    JpegQuality(u8),
    /// 캡처 후 클립보드 복사.
    CopyToClipboard(bool),
    /// 저장 후 알림.
    NotifyAfterSave(bool),
    /// 프레임 속도.
    FrameRate(FrameRate),
    /// 영상 화질.
    Quality(VideoQuality),
    /// 시스템 소리 녹음.
    SystemAudio(bool),
    /// 마이크 녹음.
    Microphone(bool),
    /// 마우스 커서 포함.
    ShowCursor(bool),
    /// 클릭 효과.
    ShowClicks(bool),
    /// 커서 모양.
    CursorShape(CursorShape),
    /// 커서 색.
    CursorColor(CursorColor),
    /// 커서 크기(백분율).
    CursorSize(u32),
    /// 카운트다운.
    Countdown(bool),
    /// 스크롤 방식.
    ScrollMode(ScrollMode),
    /// 최대 높이.
    MaxHeight(u32),
    /// 위쪽 고정 영역. `null`은 자동.
    FixedTop(Option<u32>),
    /// 아래쪽 고정 영역. `null`은 자동.
    FixedBottom(Option<u32>),
    /// 최대 대기 시간(초).
    SettleTimeoutSecs(u32),
    /// 단축키.
    Hotkey {
        /// 바꿀 기능.
        target: HotkeyTarget,
        /// 새 키 조합.
        shortcut: String,
    },
}

impl Settings {
    /// 항목 하나를 바꾼다. 값이 허용 범위를 벗어나면 바꾸지 않고 오류를 돌려준다.
    pub fn apply(&mut self, change: SettingChange) -> Result<(), SettingsError> {
        let mut next = self.clone();
        let (save, video, scroll) = (&mut next.save, &mut next.video, &mut next.scroll);
        match change {
            SettingChange::Onboarding(v) => next.onboarding = v,
            SettingChange::Folder(v) => save.folder = Some(v),
            SettingChange::FileNamePattern(v) => save.file_name_pattern = v,
            SettingChange::ImageFormat(v) => save.image_format = v,
            SettingChange::JpegQuality(v) => save.jpeg_quality = v,
            SettingChange::CopyToClipboard(v) => save.copy_to_clipboard = v,
            SettingChange::NotifyAfterSave(v) => save.notify_after_save = v,
            SettingChange::FrameRate(v) => video.frame_rate = v,
            SettingChange::Quality(v) => video.quality = v,
            SettingChange::SystemAudio(v) => video.system_audio = v,
            SettingChange::Microphone(v) => video.microphone = v,
            SettingChange::ShowCursor(v) => video.show_cursor = v,
            SettingChange::ShowClicks(v) => video.show_clicks = v,
            SettingChange::CursorShape(v) => video.cursor_shape = v,
            SettingChange::CursorColor(v) => video.cursor_color = v,
            SettingChange::CursorSize(v) => video.cursor_size = v,
            SettingChange::Countdown(v) => video.countdown = v,
            SettingChange::ScrollMode(v) => scroll.mode = v,
            SettingChange::MaxHeight(v) => scroll.max_height = v,
            SettingChange::FixedTop(v) => scroll.fixed_top = v,
            SettingChange::FixedBottom(v) => scroll.fixed_bottom = v,
            SettingChange::SettleTimeoutSecs(v) => scroll.settle_timeout_secs = v,
            SettingChange::Hotkey { target, shortcut } => {
                let keys = &mut next.hotkeys;
                let slot = match target {
                    HotkeyTarget::RegionCapture => &mut keys.region_capture,
                    HotkeyTarget::FullScreenCapture => &mut keys.full_screen_capture,
                    HotkeyTarget::FixedSizeCapture => &mut keys.fixed_size_capture,
                    HotkeyTarget::ScrollCapture => &mut keys.scroll_capture,
                    HotkeyTarget::Record => &mut keys.record,
                    HotkeyTarget::PauseRecord => &mut keys.pause_record,
                    HotkeyTarget::OpenLibrary => &mut keys.open_library,
                };
                *slot = shortcut;
            }
        }
        next.validate()?;
        *self = next;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(text: &str) -> SettingChange {
        toml::from_str(text).unwrap()
    }

    #[test]
    fn applies_values_received_from_screen() {
        let mut s = Settings::default();
        s.apply(change("key = \"frame_rate\"\nvalue = 60")).unwrap();
        s.apply(change("key = \"image_format\"\nvalue = \"jpeg\""))
            .unwrap();
        s.apply(change(
            "key = \"hotkey\"\n[value]\ntarget = \"record\"\nshortcut = \"Alt+Shift+R\"",
        ))
        .unwrap();
        assert_eq!(s.video.frame_rate, FrameRate::Fps60);
        assert_eq!(s.save.image_format, ImageFormat::Jpeg);
        assert_eq!(s.hotkeys.record, "Alt+Shift+R");
    }

    #[test]
    fn invalid_value_leaves_settings_unchanged() {
        let mut s = Settings::default();
        for bad in [
            SettingChange::JpegQuality(0),
            SettingChange::CursorSize(50),
            SettingChange::MaxHeight(0),
            SettingChange::SettleTimeoutSecs(0),
            SettingChange::FileNamePattern("  ".to_owned()),
        ] {
            assert!(s.apply(bad).is_err());
        }
        assert_eq!(s, Settings::default());
    }
}
