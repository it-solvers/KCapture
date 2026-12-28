//! 가짜 화면으로 실제 FFmpeg를 돌려 보는 시험. FFmpeg가 없으면 건너뛴다.
#![allow(clippy::unwrap_used)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

use kcapture_audio::{AudioError, AudioSource, Chunk};
use kcapture_capture::{CaptureError, FrameSource};
use kcapture_core::{Frame, PixelFormat};
use kcapture_record::{Options, RecordError, Recorder, Sounds, find_ffmpeg, recover};

/// 한 번만 화면을 주고 이후에는 바뀌지 않는 화면. `fail_after`가 지나면 오류를 낸다.
struct Still {
    size: (u32, u32),
    sent: bool,
    started: Instant,
    fail_after: Option<Duration>,
}

impl Still {
    fn boxed(width: u32, height: u32, fail_after: Option<Duration>) -> Box<Self> {
        Box::new(Self {
            size: (width, height),
            sent: false,
            started: Instant::now(),
            fail_after,
        })
    }
}

impl FrameSource for Still {
    fn next_frame(&mut self, timeout: Duration) -> Result<Option<Frame>, CaptureError> {
        if !self.sent {
            self.sent = true;
            let (w, h) = self.size;
            let data = [40, 90, 200, 255].repeat((w * h) as usize);
            return Ok(Frame::new(w, h, PixelFormat::Bgra8, Duration::ZERO, data).ok());
        }
        thread::sleep(timeout);
        match self.fail_after {
            Some(after) if self.started.elapsed() >= after => {
                Err(CaptureError::Failed("시험용 연결 끊김".to_owned()))
            }
            _ => Ok(None),
        }
    }
}

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("kcapture-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn options(&self, ffmpeg: &Path) -> Options {
        Options {
            ffmpeg: ffmpeg.to_path_buf(),
            fps: 15,
            crf: 23,
            temp: self.0.join("temp/a.mp4"),
            output: self.0.join("a.mp4"),
        }
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// (가로, 세로, 읽을 수 있는 장면 수)
fn probe(ffmpeg: &Path, file: &Path) -> (u32, u32, u64) {
    let name = if cfg!(windows) {
        "ffprobe.exe"
    } else {
        "ffprobe"
    };
    let output = Command::new(ffmpeg.with_file_name(name))
        .args(["-v", "error", "-count_frames", "-select_streams", "v:0"])
        .args([
            "-show_entries",
            "stream=width,height,nb_read_frames",
            "-of",
            "csv=p=0",
        ])
        .arg(file)
        .output()
        .unwrap();
    let text = String::from_utf8(output.stdout).unwrap();
    let values: Vec<u64> = text.trim().split(',').map(|v| v.parse().unwrap()).collect();
    (values[0] as u32, values[1] as u32, values[2])
}

fn ffmpeg() -> Option<PathBuf> {
    match find_ffmpeg() {
        Ok(path) => Some(path),
        Err(_) => {
            eprintln!("FFmpeg가 없어 녹화 시험을 건너뜁니다");
            None
        }
    }
}

#[test]
fn records_still_screen_without_paused_time() {
    let Some(ffmpeg) = ffmpeg() else { return };
    let folder = Folder::new("pause");
    // 홀수 크기는 1픽셀 줄어든다.
    let recorder = Recorder::start(
        Still::boxed(101, 51, None),
        Sounds::default(),
        folder.options(&ffmpeg),
        None,
    )
    .unwrap();
    thread::sleep(Duration::from_millis(1000));
    recorder.pause();
    // 상태는 녹화 스레드가 장면을 다 넘긴 뒤에 바뀐다. 느린 컴퓨터에서는 늦을 수 있다.
    let deadline = Instant::now() + Duration::from_secs(2);
    while !recorder.status().paused {
        assert!(Instant::now() < deadline, "일시정지가 반영되지 않았습니다");
        thread::sleep(Duration::from_millis(20));
    }
    let paused = recorder.status();
    thread::sleep(Duration::from_millis(1000));
    assert_eq!(recorder.status().frames, paused.frames);
    recorder.resume();
    thread::sleep(Duration::from_millis(1000));
    let outcome = recorder.stop().unwrap();

    assert!(outcome.interrupted.is_none());
    let seconds = outcome.duration.as_secs_f64();
    assert!((1.9..2.7).contains(&seconds), "{seconds}");
    assert_eq!(
        probe(&ffmpeg, &outcome.path),
        (100, 50, outcome.status.frames)
    );
    assert!(!folder.0.join("temp/a.mp4").exists());
}

#[test]
fn source_failure_keeps_what_was_recorded() {
    let Some(ffmpeg) = ffmpeg() else { return };
    let folder = Folder::new("fail");
    let source = Still::boxed(64, 48, Some(Duration::from_millis(600)));
    let recorder =
        Recorder::start(source, Sounds::default(), folder.options(&ffmpeg), None).unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while !recorder.is_finished() {
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(50));
    }
    let outcome = recorder.stop().unwrap();
    assert!(outcome.interrupted.unwrap().contains("연결 끊김"));
    assert!(probe(&ffmpeg, &outcome.path).2 >= 5);
}

#[test]
fn cut_off_temp_file_can_be_recovered() {
    let Some(ffmpeg) = ffmpeg() else { return };
    let folder = Folder::new("recover");
    let options = folder.options(&ffmpeg);
    let recorder = Recorder::start(
        Still::boxed(64, 48, None),
        Sounds::default(),
        options.clone(),
        None,
    )
    .unwrap();
    thread::sleep(Duration::from_millis(5500));
    // 끝내기 전의 임시 파일을 복사해 끝을 잘라, 강제 종료로 남은 파일을 흉내 낸다.
    let mut data = fs::read(&options.temp).unwrap();
    recorder.stop().unwrap();
    data.truncate(data.len() - 20);
    let broken = folder.0.join("broken.mp4");
    fs::write(&broken, data).unwrap();

    let saved = folder.0.join("saved.mp4");
    recover(&ffmpeg, &broken, &saved).unwrap();
    assert!(probe(&ffmpeg, &saved).2 >= 15);
    assert!(!broken.exists());
}

#[test]
fn never_overwrites_an_existing_file() {
    let Some(ffmpeg) = ffmpeg() else { return };
    let folder = Folder::new("exists");
    let options = folder.options(&ffmpeg);
    fs::write(&options.output, "keep").unwrap();
    let result = Recorder::start(
        Still::boxed(64, 48, None),
        Sounds::default(),
        options.clone(),
        None,
    );
    assert!(matches!(result, Err(RecordError::AlreadyExists(_))));
    assert_eq!(fs::read_to_string(&options.output).unwrap(), "keep");
}

#[test]
fn interruption_saves_and_keeps_the_reason() {
    let Some(ffmpeg) = ffmpeg() else { return };
    let folder = Folder::new("interrupt");
    let recorder = Recorder::start(
        Still::boxed(64, 48, None),
        Sounds::default(),
        folder.options(&ffmpeg),
        None,
    )
    .unwrap();
    thread::sleep(Duration::from_millis(500));
    recorder.interrupt("저장 공간 부족 시험".to_owned());
    let outcome = recorder.stop().unwrap();
    assert_eq!(outcome.interrupted.as_deref(), Some("저장 공간 부족 시험"));
    assert!(probe(&ffmpeg, &outcome.path).2 >= 5);
}

/// 지난번 이후의 시간만큼 낮은 소리를 주는 가짜 녹음.
struct Hum(Instant);

impl AudioSource for Hum {
    fn drain(&mut self) -> Result<Vec<Chunk>, AudioError> {
        let start = self.0;
        let frames = (start.elapsed().as_secs_f64() * f64::from(kcapture_audio::RATE)) as usize;
        if frames == 0 {
            return Ok(Vec::new());
        }
        self.0 = start + Duration::from_secs_f64(frames as f64 / f64::from(kcapture_audio::RATE));
        let samples = (0..frames * 2)
            .map(|i| if (i / 200) % 2 == 0 { 2000 } else { -2000 })
            .collect();
        Ok(vec![Chunk { start, samples }])
    }
}

/// 소리 길이(초). 소리가 없으면 `None`.
fn sound_seconds(ffmpeg: &Path, file: &Path) -> Option<f64> {
    let output = Command::new(ffmpeg.with_file_name("ffprobe"))
        .args(["-v", "error", "-select_streams", "a:0"])
        .args(["-show_entries", "stream=duration", "-of", "csv=p=0"])
        .arg(file)
        .output()
        .unwrap();
    String::from_utf8(output.stdout)
        .unwrap()
        .trim()
        .parse()
        .ok()
}

#[test]
fn sound_is_as_long_as_the_video_without_paused_time() {
    let Some(ffmpeg) = ffmpeg() else { return };
    let folder = Folder::new("sound");
    let recorder = Recorder::start(
        Still::boxed(64, 48, None),
        Sounds {
            system: Some(Box::new(Hum(Instant::now()))),
            microphone: None,
        },
        folder.options(&ffmpeg),
        None,
    )
    .unwrap();
    thread::sleep(Duration::from_millis(800));
    recorder.pause();
    thread::sleep(Duration::from_millis(1000));
    recorder.resume();
    thread::sleep(Duration::from_millis(800));
    let outcome = recorder.stop().unwrap();

    assert!(outcome.sounds.iter().all(|s| s.lost.is_none()));
    assert!(
        outcome.sounds.iter().all(|s| s.short_ms.abs() < 200),
        "{:?}",
        outcome.sounds
    );
    let video = outcome.duration.as_secs_f64();
    let sound = sound_seconds(&ffmpeg, &outcome.path).unwrap();
    assert!((sound - video).abs() < 0.1, "{sound} {video}");
    assert!(!folder.0.join("temp/a.mp4").exists());
    assert!(!folder.0.join("temp/a.pcm").exists());
}

#[test]
fn computer_sound_and_microphone_become_one_track() {
    let Some(ffmpeg) = ffmpeg() else { return };
    let folder = Folder::new("mix");
    let sounds = Sounds {
        system: Some(Box::new(Hum(Instant::now()))),
        microphone: Some(Box::new(Hum(Instant::now()))),
    };
    let recorder = Recorder::start(
        Still::boxed(64, 48, None),
        sounds,
        folder.options(&ffmpeg),
        None,
    )
    .unwrap();
    thread::sleep(Duration::from_millis(1200));
    let outcome = recorder.stop().unwrap();

    let video = outcome.duration.as_secs_f64();
    let sound = sound_seconds(&ffmpeg, &outcome.path).unwrap();
    assert!((sound - video).abs() < 0.1, "{sound} {video}");
    assert!(!folder.0.join("temp/a.pcm").exists());
    assert!(!folder.0.join("temp/a.mic.pcm").exists());
}
