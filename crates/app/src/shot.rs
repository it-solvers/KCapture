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
        Command::App => crate::gui::run(crate::gui::Mode::Tray)?,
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
            let frame = grab(&system_capturer(), options.monitor)?;
            if store(&frame, &settings, &options)?.warning.is_some() {
                anyhow::bail!("클립보드 복사에 실패했습니다");
            }
        }
        Command::Select(options) => crate::gui::run(crate::gui::Mode::Once(options))?,
        Command::Scroll(options) => match options.rect {
            Some(rect) => {
                let capturer = system_capturer();
                let number = options.shot.monitor.unwrap_or(1);
                let monitor = capturer
                    .monitors()?
                    .get(number.saturating_sub(1))
                    .map(|m| m.id)
                    .with_context(|| format!("{number}번 모니터가 없습니다"))?;
                let target = CaptureTarget::Region { monitor, rect };
                crate::scroll_session::record(&capturer, &target, &options)?;
            }
            None => crate::gui::run(crate::gui::Mode::Scroll(options))?,
        },
    }
    Ok(())
}

/// 저장 결과.
#[derive(Debug, Clone)]
pub struct Stored {
    pub path: PathBuf,
    /// 클립보드에도 복사했는지 여부.
    pub copied: bool,
    /// 저장 뒤의 복사 실패 안내.
    pub warning: Option<String>,
}

/// 프레임을 설정과 옵션에 따라 저장하고, 필요하면 클립보드에 복사한 뒤 결과를 출력한다.
///
/// 저장에 실패하면 오류를 돌려준다. 저장 뒤의 복사 실패는 [`Stored::warning`]에 담는다.
pub fn store(frame: &Frame, settings: &Settings, options: &ShotOptions) -> anyhow::Result<Stored> {
    let path = save_frame(frame, settings, options, now())?;
    println!(
        "저장했습니다: {} ({}×{} 픽셀)",
        path.display(),
        frame.width(),
        frame.height()
    );
    let mut stored = Stored {
        path,
        copied: false,
        warning: None,
    };
    if options.clipboard.unwrap_or(settings.save.copy_to_clipboard) {
        match kcapture_platform::copy_image(frame) {
            Ok(()) => {
                stored.copied = true;
                println!("클립보드에 복사했습니다");
            }
            Err(e) => {
                let warning = format!("파일은 저장되었습니다. {e}");
                eprintln!("{warning}");
                stored.warning = Some(warning);
            }
        }
    }
    Ok(stored)
}

/// 번호(1부터, 기본 1)에 해당하는 모니터를 찍는다.
fn grab(capturer: &impl ScreenCapturer, number: Option<usize>) -> anyhow::Result<Frame> {
    let monitors = capturer.monitors()?;
    let number = number.unwrap_or(1);
    let monitor = number
        .checked_sub(1)
        .and_then(|i| monitors.get(i))
        .with_context(|| {
            format!(
                "{number}번 모니터가 없습니다. 연결된 모니터는 {}대입니다. monitors 명령으로 번호를 확인하세요.",
                monitors.len()
            )
        })?;
    Ok(capturer.grab(&CaptureTarget::Monitor { id: monitor.id })?)
}

/// 설정과 옵션에 따른 폴더·형식으로 저장하고 경로를 돌려준다.
fn save_frame(
    frame: &Frame,
    settings: &Settings,
    options: &ShotOptions,
    time: LocalTime,
) -> anyhow::Result<PathBuf> {
    let dir = match options.out.clone().or_else(|| settings.save.folder.clone()) {
        Some(dir) => dir,
        None => default_save_dir()?,
    };
    let stem = file_stem(
        &settings.save.file_name_pattern,
        CaptureKind::Screenshot,
        time,
    );
    Ok(save_new(
        frame,
        &dir,
        &stem,
        options.format.unwrap_or(settings.save.image_format),
        settings.save.jpeg_quality,
    )?)
}

/// 지금의 현지 시각.
pub fn now() -> LocalTime {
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
        let capturer = FakeCapturer::new(&[(4, 3), (6, 5)]);

        let frame = grab(&capturer, Some(2)).unwrap();
        let path = save_frame(&frame, &settings, &ShotOptions::default(), TIME).unwrap();
        assert_eq!(path, dir.join("캡처_2026-11-28_09-05.png"));
        assert_eq!((frame.width(), frame.height()), (6, 5));
        assert!(path.is_file());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn missing_monitor_is_explained() {
        let result = grab(&FakeCapturer::new(&[(1, 1)]), Some(3));
        assert!(result.err().unwrap().to_string().contains("3번 모니터"));
    }
}
