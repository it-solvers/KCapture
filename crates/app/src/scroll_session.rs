//! 스크롤 캡처 실행: 화면을 받아 이어 붙여 저장한다. 지금은 명령줄에서만 쓴다.

use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Seek};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use anyhow::Context;
use kcapture_capture::{ScreenCapturer, save_rows_new};
use kcapture_core::CaptureTarget;
use kcapture_core::file_name::{CaptureKind, file_stem};
use kcapture_core::settings::{Settings, default_config_path, default_save_dir};
use kcapture_scroll::{Control, End, Options, Outcome, Status, run};

use crate::cli::ScrollOptions;

const FIRST_FRAME: Duration = Duration::from_secs(5);
/// 움직임이 한 번도 없으면 끝내는 시간.
const NO_MOVE_LIMIT: Duration = Duration::from_secs(30);
/// 명령줄 실행의 최대 시간.
const TIME_LIMIT: Duration = Duration::from_secs(180);
/// 겹침을 이 횟수 이상 연속으로 못 찾고, 그 상태가 [`FAILING_LIMIT`]을 넘으면 멈춘다.
const MAX_FAILURES: u32 = 3;
/// 화면이 잠깐 가려지는 경우에는 멈추지 않도록 기다리는 시간.
const FAILING_LIMIT: Duration = Duration::from_secs(2);

/// 이어 붙인 행을 담는 임시 파일. 버려지면 지운다.
struct TempRows(PathBuf);

impl TempRows {
    fn create() -> std::io::Result<(Self, File)> {
        let path = std::env::temp_dir().join(format!("KCapture-scroll-{}.raw", std::process::id()));
        let file = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .open(&path)?;
        Ok((Self(path), file))
    }
}

impl Drop for TempRows {
    fn drop(&mut self) {
        if let Err(e) = fs::remove_file(&self.0) {
            eprintln!("임시 파일을 지우지 못했습니다: {}: {e}", self.0.display());
        }
    }
}

/// 진행을 보고 계속할지 정한다. 끝내는 이유가 있으면 함께 돌려준다.
fn decide(status: &Status, idle_limit: Duration) -> (Control, Option<&'static str>) {
    match status.outcome {
        Some(Outcome::MaxHeight { .. }) => {
            return (Control::Finish, Some("최대 높이에 닿았습니다"));
        }
        Some(Outcome::NoOverlap { failures })
            if failures >= MAX_FAILURES
                && status.idle.unwrap_or(status.elapsed) >= FAILING_LIMIT =>
        {
            return (
                Control::Finish,
                Some("겹치는 부분을 계속 찾지 못해 멈췄습니다. 더 천천히 스크롤하세요"),
            );
        }
        _ => {}
    }
    match status.idle {
        Some(idle) if idle >= idle_limit => {
            (Control::Finish, Some("더 이어 붙일 것이 없어 끝냅니다"))
        }
        None if status.elapsed >= NO_MOVE_LIMIT => {
            (Control::Finish, Some("스크롤이 없어 끝냅니다"))
        }
        _ if status.elapsed >= TIME_LIMIT => (Control::Finish, Some("시간 제한으로 끝냅니다")),
        _ => (Control::Continue, None),
    }
}

/// `target`을 따라가며 이어 붙이고 저장한다.
pub fn record(
    capturer: &impl ScreenCapturer,
    target: &CaptureTarget,
    options: &ScrollOptions,
) -> anyhow::Result<()> {
    let settings = Settings::load(&default_config_path()?)?;
    let stitch = Options {
        fixed_top: settings.scroll.fixed_top,
        fixed_bottom: settings.scroll.fixed_bottom,
        max_height: settings.scroll.max_height,
    };
    let (temp, file) = TempRows::create().context("임시 파일을 만들지 못했습니다")?;
    let mut source = capturer.watch(target)?;
    println!(
        "시작합니다. 화면을 천천히 스크롤하세요. {}초 동안 움직임이 없으면 끝납니다.",
        options.idle
    );

    let idle_limit = Duration::from_secs(options.idle);
    let (mut frames, mut failures) = (0_u32, 0_u32);
    let mut busy = Duration::ZERO;
    let mut last = Instant::now();
    let mut waited = false;
    let mut reported = 0;
    let mut reason = "";
    let end = run(
        |timeout| {
            // 직전 화면을 받은 뒤 다시 달라고 할 때까지가 처리 시간이다.
            if waited {
                busy += last.elapsed();
            }
            let frame = source.next_frame(timeout);
            waited = matches!(frame, Ok(Some(_)));
            last = Instant::now();
            frame
        },
        stitch,
        BufWriter::new(file),
        FIRST_FRAME,
        |status| {
            if status.outcome.is_some() {
                frames += 1;
            }
            if matches!(status.outcome, Some(Outcome::NoOverlap { .. })) {
                failures += 1;
            }
            if status.height >= reported + 1000 {
                reported = status.height;
                println!("이어 붙인 길이 {}px", status.height);
            }
            let (control, why) = decide(status, idle_limit);
            if let Some(why) = why {
                reason = why;
            }
            control
        },
    )?;
    drop(source);
    let End::Done(stitched) = end else {
        println!("취소했습니다");
        return Ok(());
    };
    println!("{reason}");
    println!(
        "받은 화면 {frames}장, 겹침 실패 {failures}번, 화면당 평균 처리 {}ms",
        busy.checked_div(frames.max(1))
            .unwrap_or_default()
            .as_millis()
    );

    let mut file = stitched
        .output
        .into_inner()
        .map_err(|e| e.into_error())
        .context("임시 파일을 쓰지 못했습니다")?;
    file.rewind().context("임시 파일을 읽지 못했습니다")?;
    let dir = match options
        .shot
        .out
        .clone()
        .or_else(|| settings.save.folder.clone())
    {
        Some(dir) => dir,
        None => default_save_dir()?,
    };
    let stem = file_stem(
        &settings.save.file_name_pattern,
        CaptureKind::Scroll,
        crate::shot::now(),
    );
    let path = save_rows_new(
        &mut BufReader::new(file),
        (stitched.width, stitched.height),
        &dir,
        &stem,
        options.shot.format.unwrap_or(settings.save.image_format),
        settings.save.jpeg_quality,
    )?;
    println!(
        "저장했습니다: {} ({}×{} 픽셀)",
        path.display(),
        stitched.width,
        stitched.height
    );
    drop(temp);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(outcome: Option<Outcome>, idle: Option<u64>, elapsed: u64) -> Status {
        Status {
            height: 100,
            outcome,
            idle: idle.map(Duration::from_secs),
            elapsed: Duration::from_secs(elapsed),
        }
    }

    #[test]
    fn stops_for_idle_limit_failures_and_max_height() {
        let limit = Duration::from_secs(4);
        let ends = |s| decide(&s, limit).0 == Control::Finish;
        assert!(!ends(status(None, None, 5)));
        assert!(!ends(status(None, Some(3), 5)));
        assert!(ends(status(None, Some(4), 9)));
        assert!(ends(status(None, None, 30)));
        assert!(ends(status(Some(Outcome::MaxHeight { rows: 0 }), None, 1)));
        let fail = |failures, idle| status(Some(Outcome::NoOverlap { failures }), Some(idle), 9);
        assert!(!ends(fail(2, 3)));
        assert!(!ends(fail(30, 1)));
        assert!(ends(fail(3, 2)));
    }
}
