use super::*;

/// 테스트마다 따로 쓰는 임시 폴더. 끝나면 지운다.
struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("KCapture-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn file(&self) -> PathBuf {
        self.0.join("sub").join("config.toml")
    }

    fn write(&self, text: &str) -> PathBuf {
        let path = self.file();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn missing_file_gives_default_without_creating_it() {
    let dir = TempDir::new("missing");
    assert_eq!(Settings::load(&dir.file()).unwrap(), Settings::default());
    assert!(!dir.file().exists());
}

#[test]
fn saved_settings_load_again() {
    let dir = TempDir::new("roundtrip");
    let mut settings = Settings::default();
    settings.save.folder = Some(PathBuf::from("저장 폴더"));
    settings.save.image_format = ImageFormat::Jpeg;
    settings.hotkeys.open_library = "Alt+Shift+K".to_owned();
    settings.video.frame_rate = FrameRate::Fps60;
    settings.scroll.fixed_top = Some(80);
    settings.onboarding = Onboarding::Tour;
    settings.fixed_size = SizePreset {
        width: 640,
        height: 480,
    };
    settings.save(&dir.file()).unwrap();
    assert_eq!(Settings::load(&dir.file()).unwrap(), settings);

    // 기존 파일을 덮어써도 된다.
    settings.video.countdown = false;
    settings.save(&dir.file()).unwrap();
    assert_eq!(Settings::load(&dir.file()).unwrap(), settings);
}

#[test]
fn partial_file_is_filled_with_defaults() {
    let dir = TempDir::new("partial");
    let path = dir.write("[video]\nframe_rate = 15\n");
    let mut expected = Settings::default();
    expected.video.frame_rate = FrameRate::Fps15;
    assert_eq!(Settings::load(&path).unwrap(), expected);
}

#[test]
fn broken_file_is_an_error_and_is_kept() {
    let dir = TempDir::new("broken");
    let path = dir.write("[video\n");
    assert!(matches!(
        Settings::load(&path),
        Err(SettingsError::Parse { .. })
    ));
    assert_eq!(fs::read_to_string(&path).unwrap(), "[video\n");
}

#[test]
fn unsupported_frame_rate_is_rejected() {
    let dir = TempDir::new("fps");
    let path = dir.write("[video]\nframe_rate = 24\n");
    assert!(matches!(
        Settings::load(&path),
        Err(SettingsError::Parse { .. })
    ));
}

#[test]
fn out_of_range_values_are_rejected_on_load_and_save() {
    let dir = TempDir::new("range");
    let path = dir.write("[save]\njpeg_quality = 0\n");
    assert!(matches!(
        Settings::load(&path),
        Err(SettingsError::Invalid(_))
    ));

    let mut settings = Settings::default();
    settings.presets.push(SizePreset {
        width: 0,
        height: 10,
    });
    assert!(matches!(
        settings.save(&path),
        Err(SettingsError::Invalid(_))
    ));
}

#[test]
fn defaults_follow_screen_design() {
    let s = Settings::default();
    assert_eq!(s.save.jpeg_quality, 90);
    assert_eq!(s.hotkeys.record, "Alt+Shift+5");
    assert_eq!(s.hotkeys.open_library, "Alt+Shift+L");
    assert_eq!(u32::from(s.video.frame_rate), 30);
    assert_eq!(s.scroll.max_height, 30_000);
    assert_eq!(s.presets.len(), 3);
}
