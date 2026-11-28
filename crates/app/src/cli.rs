//! 명령줄 해석.

use std::ffi::OsString;
use std::path::PathBuf;

use anyhow::{Context, bail};
use kcapture_core::settings::ImageFormat;

pub const USAGE: &str = "사용법:
  KCapture                           메뉴 막대 앱 실행
  KCapture monitors                  모니터 목록
  KCapture shot [옵션]               모니터 전체를 캡처해 저장
    --monitor 번호                   monitors에 나온 번호(기본: 1, 주 모니터)
    --format png|jpeg                저장 형식(기본: 설정값)
    --out 폴더                       저장 폴더(기본: 설정값)
    --clipboard | --no-clipboard     클립보드 복사(기본: 설정값)
  KCapture select [옵션]             화면에서 영역 또는 고정 크기를 골라 저장
    --format, --out, --clipboard, --no-clipboard는 shot과 같음";

/// 실행할 명령.
#[derive(Debug, PartialEq, Eq)]
pub enum Command {
    /// 메뉴 막대에 상주하는 앱을 실행한다.
    App,
    Help,
    Monitors,
    Shot(ShotOptions),
    Select(ShotOptions),
}

/// 스크린샷 옵션. 없는 값은 설정을 따른다.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ShotOptions {
    /// 1부터 세는 모니터 번호.
    pub monitor: Option<usize>,
    pub format: Option<ImageFormat>,
    pub out: Option<PathBuf>,
    pub clipboard: Option<bool>,
}

pub fn parse(args: impl IntoIterator<Item = OsString>) -> anyhow::Result<Command> {
    let mut args = args.into_iter();
    let Some(first) = args.next() else {
        return Ok(Command::App);
    };
    match first.to_str() {
        Some("help" | "--help" | "-h") => Ok(Command::Help),
        Some("monitors") => match args.next() {
            None => Ok(Command::Monitors),
            Some(extra) => bail!("알 수 없는 옵션입니다: {}\n{USAGE}", extra.display()),
        },
        Some("shot") => parse_shot(args).map(Command::Shot),
        Some("select") => {
            let options = parse_shot(args)?;
            if options.monitor.is_some() {
                bail!("select에는 --monitor를 쓸 수 없습니다. 화면에서 고르세요.");
            }
            Ok(Command::Select(options))
        }
        _ => bail!("알 수 없는 명령입니다: {}\n{USAGE}", first.display()),
    }
}

fn parse_shot(mut args: impl Iterator<Item = OsString>) -> anyhow::Result<ShotOptions> {
    let mut options = ShotOptions::default();
    while let Some(arg) = args.next() {
        let mut value = || {
            args.next()
                .filter(|v| !v.to_string_lossy().starts_with("--"))
                .with_context(|| format!("{} 뒤에 값이 필요합니다", arg.display()))
        };
        match arg.to_str() {
            Some("--monitor") => {
                let text = value()?;
                let number = text
                    .to_str()
                    .and_then(|t| t.parse().ok())
                    .filter(|&n| n >= 1)
                    .context("모니터 번호는 1 이상의 숫자여야 합니다")?;
                options.monitor = Some(number);
            }
            Some("--format") => {
                options.format = Some(match value()?.to_str() {
                    Some("png") => ImageFormat::Png,
                    Some("jpeg" | "jpg") => ImageFormat::Jpeg,
                    _ => bail!("저장 형식은 png 또는 jpeg입니다"),
                });
            }
            Some("--out") => options.out = Some(PathBuf::from(value()?)),
            Some("--clipboard") => options.clipboard = Some(true),
            Some("--no-clipboard") => options.clipboard = Some(false),
            _ => bail!("알 수 없는 옵션입니다: {}\n{USAGE}", arg.display()),
        }
    }
    Ok(options)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(args: &[&str]) -> anyhow::Result<Command> {
        parse(args.iter().map(OsString::from))
    }

    #[test]
    fn parses_commands() {
        assert_eq!(run(&[]).unwrap(), Command::App);
        assert_eq!(run(&["help"]).unwrap(), Command::Help);
        assert_eq!(run(&["monitors"]).unwrap(), Command::Monitors);
        assert_eq!(
            run(&["shot"]).unwrap(),
            Command::Shot(ShotOptions::default())
        );
        assert_eq!(
            run(&[
                "shot",
                "--monitor",
                "2",
                "--format",
                "jpeg",
                "--out",
                "d",
                "--no-clipboard"
            ])
            .unwrap(),
            Command::Shot(ShotOptions {
                monitor: Some(2),
                format: Some(ImageFormat::Jpeg),
                out: Some(PathBuf::from("d")),
                clipboard: Some(false),
            })
        );
    }

    #[test]
    fn rejects_bad_input() {
        for args in [
            &["x"][..],
            &["monitors", "x"],
            &["shot", "--monitor", "0"],
            &["shot", "--monitor"],
            &["shot", "--out", "--no-clipboard"],
            &["shot", "--format", "gif"],
            &["shot", "--unknown"],
            &["select", "--monitor", "1"],
        ] {
            assert!(run(args).is_err(), "{args:?}");
        }
    }
}
