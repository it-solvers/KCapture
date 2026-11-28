//! 실제 화면을 녹화해 보는 확인용 실행 파일.
//!
//! `cargo run --release -p KCapture-record --example record_screen -- 초 프레임 [가로 세로]`

use std::path::PathBuf;
use std::thread;
use std::time::Duration;

use kcapture_capture::{ScreenCapturer, system_capturer};
use kcapture_core::{CaptureTarget, Rect};
use kcapture_record::{Options, Recorder, Sounds, crf, find_ffmpeg, temp_path};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let numbers: Vec<u32> = std::env::args()
        .skip(1)
        .map(|v| v.parse())
        .collect::<Result<_, _>>()?;
    let seconds = numbers.first().copied().unwrap_or(10);
    let fps = numbers.get(1).copied().unwrap_or(30);
    let capturer = system_capturer();
    let monitor = *capturer.monitors()?.first().ok_or("모니터가 없습니다")?;
    let target = match numbers.get(2..4) {
        Some([w, h]) => CaptureTarget::Region {
            monitor: monitor.id,
            rect: Rect {
                x: 0,
                y: 0,
                w: *w,
                h: *h,
            },
        },
        _ => CaptureTarget::Monitor { id: monitor.id },
    };
    let folder = PathBuf::from("target/record-test");
    let stem = format!("시험_{seconds}s_{fps}fps_{}", std::process::id());
    let options = Options {
        ffmpeg: find_ffmpeg()?,
        fps,
        crf: crf(Default::default()),
        temp: temp_path(&folder, &stem),
        output: folder.join(format!("{stem}.mp4")),
    };
    // 환경 변수 KC_MIC이 있으면 마이크도 녹음한다.
    let sounds = Sounds {
        system: Some(kcapture_audio::system_audio()?),
        microphone: std::env::var_os("KC_MIC")
            .map(|_| kcapture_audio::microphone())
            .transpose()?,
    };
    let recorder = Recorder::start(capturer.watch_at(&target, fps)?, sounds, options, None)?;
    for _ in 0..seconds {
        thread::sleep(Duration::from_secs(1));
        if recorder.is_finished() {
            break;
        }
    }
    let outcome = recorder.stop()?;
    let status = outcome.status;
    println!(
        "저장: {} · 길이 {:.2}초 · 장면 {} · 늦게 채운 장면 {} ({:.2}%)",
        outcome.path.display(),
        outcome.duration.as_secs_f64(),
        status.frames,
        status.late,
        status.late as f64 * 100.0 / status.frames.max(1) as f64
    );
    for sound in &outcome.sounds {
        println!(
            "{}: 끝 차이 {}ms · 중간에 채움 {}ms · 버림 {}ms{}",
            sound.kind.name(),
            sound.short_ms,
            sound.filled.as_millis(),
            sound.dropped.as_millis(),
            sound
                .lost
                .as_deref()
                .map(|r| format!(" · 끊김: {r}"))
                .unwrap_or_default()
        );
    }
    if let Some(reason) = outcome.interrupted {
        println!("중단 이유: {reason}");
    }
    Ok(())
}
