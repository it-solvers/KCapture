//! 명령 실행.

use std::path::PathBuf;

use anyhow::Context;
use chrono::{Datelike, Local, Timelike};
use kcapture_capture::{ScreenCapturer, save_new, system_capturer};
use kcapture_core::file_name::{CaptureKind, LocalTime, file_stem};
use kcapture_core::settings::{Settings, default_config_path, default_save_dir};
use kcapture_core::{CaptureTarget, Frame};

use crate::cli::{Command, ShotOptions, USAGE};

pub fn execute(command: Command) -> anyhow::Result<()> {
    match command {
        Command::Help => {
            println!("K캡처 {}", env!("CARGO_PKG_VERSION"));
            println!("설정 파일: {}", default_config_path()?.display());
            println!("{USAGE}");
        }
        Command::Monitors => {
            for (number, m) in (1..).zip(system_capturer().monitors()?) {
                let primary = if m.is_primary { " (주 모니터)" } else { "" };
                println!(
                    "{number}: {}×{} 픽셀, 배율 {}{primary}",
                    m.width, m.height, m.scale
                );
            }
        }
        Command::Shot(options) => {
            let settings = Settings::load(&default_config_path()?)?;
            let saved = take(&system_capturer(), &settings, &options, now())?;
            println!(
                "저장했습니다: {} ({}×{} 픽셀)",
                saved.path.display(),
                saved.frame.width(),
                saved.frame.height()
            );
            if options.clipboard.unwrap_or(settings.save.copy_to_clipboard) {
                kcapture_platform::copy_image(&saved.frame).context("파일은 저장되었습니다")?;
                println!("클립보드에 복사했습니다");
            }
        }
    }
    Ok(())
}

struct Saved {
    path: PathBuf,
    frame: Frame,
}

/// 모니터 한 대를 찍어 저장한다.
fn take(
    capturer: &impl ScreenCapturer,
    settings: &Settings,
    options: &ShotOptions,
    time: LocalTime,
) -> anyhow::Result<Saved> {
    let monitors = capturer.monitors()?;
    let number = options.monitor.unwrap_or(1);
    let monitor = number
        .checked_sub(1)
        .and_then(|i| monitors.get(i))
        .with_context(|| {
            format!(
                "{number}번 모니터가 없습니다. 연결된 모니터는 {}대입니다. monitors 명령으로 번호를 확인하세요.",
                monitors.len()
            )
        })?;
    let frame = capturer.grab(&CaptureTarget::Monitor { id: monitor.id })?;
    let dir = match options.out.clone().or_else(|| settings.save.folder.clone()) {
        Some(dir) => dir,
        None => default_save_dir()?,
    };
    let stem = file_stem(
        &settings.save.file_name_pattern,
        CaptureKind::Screenshot,
        time,
    );
    let path = save_new(
        &frame,
        &dir,
        &stem,
        options.format.unwrap_or(settings.save.image_format),
        settings.save.jpeg_quality,
    )?;
    Ok(Saved { path, frame })
}

fn now() -> LocalTime {
    let now = Local::now();
    LocalTime {
        year: now.year(),
        month: now.month(),
        day: now.day(),
        hour: now.hour(),
        minute: now.minute(),
    }
}

#[cfg(test)]
mod tests {
    use kcapture_capture::fake::FakeCapturer;

    use super::*;

    const TIME: LocalTime = LocalTime {
        year: 2026,
        month: 11,
        day: 28,
        hour: 9,
        minute: 5,
    };

    #[test]
    fn saves_selected_monitor_into_configured_folder() {
        let dir = std::env::temp_dir().join(format!("KCapture-shot-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut settings = Settings::default();
        settings.save.folder = Some(dir.clone());
        let options = ShotOptions {
            monitor: Some(2),
            ..ShotOptions::default()
        };
        let capturer = FakeCapturer::new(&[(4, 3), (6, 5)]);

        let saved = take(&capturer, &settings, &options, TIME).unwrap();
        assert_eq!(saved.path, dir.join("캡처_2026-11-28_09-05.png"));
        assert_eq!((saved.frame.width(), saved.frame.height()), (6, 5));
        assert!(saved.path.is_file());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn missing_monitor_is_explained() {
        let options = ShotOptions {
            monitor: Some(3),
            ..ShotOptions::default()
        };
        let result = take(
            &FakeCapturer::new(&[(1, 1)]),
            &Settings::default(),
            &options,
            TIME,
        );
        assert!(result.err().unwrap().to_string().contains("3번 모니터"));
    }
}
