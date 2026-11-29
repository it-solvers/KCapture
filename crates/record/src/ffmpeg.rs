//! FFmpeg를 별도 프로그램으로 실행한다.

use std::collections::VecDeque;
use std::env;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ChildStdin;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use ffmpeg_sidecar::child::FfmpegChild;
use ffmpeg_sidecar::command::FfmpegCommand;
use ffmpeg_sidecar::event::{FfmpegEvent, LogLevel};
use kcapture_audio::RATE;
use kcapture_core::settings::VideoQuality;

use crate::RecordError;
use crate::sound::audio_paths;

/// 컴퓨터 소리와 마이크를 하나로 합치는 FFmpeg 필터.
const MIX: &str =
    "[1:a][2:a]amix=inputs=2:duration=longest:normalize=0,alimiter=limit=0.97:level=false[sound]";
/// 소리를 압축하는 비트 전송률.
const AUDIO_BITRATE: &str = "160k";

/// 처리한 영상 위치를 받는 곳.
pub(crate) type Progress = Box<dyn FnMut(Duration) + Send>;

/// 오류 안내에 남기는 마지막 줄 수.
const KEPT_LINES: usize = 4;

/// 이보다 큰 화면(4K)은 장면 한 장이 커서, 인코더가 쌓아 두는 장면 수와 프레임 속도를 줄인다.
const LARGE_PIXELS: u64 = 3840 * 2160;

/// 4K보다 큰 화면에서 쓰는 가장 높은 프레임 속도. 6016×3384의 60프레임은 인코더가 따라가지 못해
/// 영상이 거의 멈춘다(2026-11-29 측정).
const LARGE_FPS: u32 = 30;

/// `width`×`height` 영상을 녹화할 때 실제로 쓰는 프레임 속도. 4K보다 크면 30을 넘지 않는다.
pub fn frame_rate(width: u32, height: u32, fps: u32) -> u32 {
    if is_large(width, height) {
        fps.min(LARGE_FPS)
    } else {
        fps
    }
}

fn is_large(width: u32, height: u32) -> bool {
    u64::from(width) * u64::from(height) > LARGE_PIXELS
}

/// 화질 설정에 해당하는 H.264 화질 값(CRF). 작을수록 화질이 높고 파일이 크다.
pub fn crf(quality: VideoQuality) -> u8 {
    match quality {
        VideoQuality::Low => 28,
        VideoQuality::Medium => 23,
        VideoQuality::High => 18,
    }
}

/// FFmpeg 실행 파일을 찾는다.
///
/// 환경 변수 `KCAPTURE_FFMPEG`, 이 프로그램에 함께 넣은 위치, 흔한 설치 위치, `PATH` 순서다.
pub fn find_ffmpeg() -> Result<PathBuf, RecordError> {
    let name = if cfg!(windows) {
        "ffmpeg.exe"
    } else {
        "ffmpeg"
    };
    let chosen = env::var_os("KCAPTURE_FFMPEG").map(PathBuf::from);
    let beside = env::current_exe().ok().and_then(|exe| {
        let folder = exe.parent()?.to_path_buf();
        Some([folder.join(name), folder.join("../Resources").join(name)])
    });
    let usual = ["/opt/homebrew/bin", "/usr/local/bin"]
        .into_iter()
        .filter(|_| cfg!(target_os = "macos"))
        .map(|folder| Path::new(folder).join(name));
    let listed = env::var_os("PATH")
        .map(|path| env::split_paths(&path).collect::<Vec<_>>())
        .unwrap_or_default();
    chosen
        .into_iter()
        .chain(beside.into_iter().flatten())
        .chain(usual)
        .chain(listed.into_iter().map(|folder| folder.join(name)))
        .find(|path| path.is_file())
        .ok_or(RecordError::MissingFfmpeg)
}

/// 녹화 중 임시 파일을 두는 위치. 저장 폴더 안의 숨은 폴더다.
pub fn temp_path(save_folder: &Path, stem: &str) -> PathBuf {
    save_folder
        .join(".kcapture-temp")
        .join(format!("{stem}.mp4"))
}

/// 실행 중인 FFmpeg. 오류 출력을 계속 비워 파이프가 막히지 않게 한다.
struct Process {
    child: FfmpegChild,
    errors: JoinHandle<VecDeque<String>>,
}

impl Process {
    fn spawn(
        command: &mut FfmpegCommand,
        mut progress: Option<Progress>,
    ) -> Result<Self, RecordError> {
        let mut child = command.spawn()?;
        let events = child
            .iter()
            .map_err(|e| RecordError::Encoder(e.to_string()))?;
        let errors = thread::spawn(move || {
            let mut lines = VecDeque::new();
            for event in events {
                match event {
                    FfmpegEvent::Log(LogLevel::Error | LogLevel::Fatal, line)
                    | FfmpegEvent::Error(line) => {
                        lines.push_back(line);
                        if lines.len() > KEPT_LINES {
                            lines.pop_front();
                        }
                    }
                    FfmpegEvent::Progress(state) => {
                        if let (Some(report), Some(at)) = (&mut progress, position(&state.time)) {
                            report(at);
                        }
                    }
                    _ => {}
                }
            }
            lines
        });
        Ok(Self { child, errors })
    }

    fn finish(mut self) -> Result<(), RecordError> {
        let status = self.child.wait()?;
        let lines = self.errors.join().unwrap_or_default();
        if status.success() {
            Ok(())
        } else {
            let text = Vec::from(lines).join(" / ");
            Err(RecordError::Encoder(if text.is_empty() {
                status.to_string()
            } else {
                text
            }))
        }
    }
}

/// "시:분:초.소수" 표시를 시간으로 바꾼다.
fn position(text: &str) -> Option<Duration> {
    let mut seconds = 0.0;
    for part in text.split(':') {
        seconds = seconds * 60.0 + part.trim().parse::<f64>().ok()?;
    }
    Duration::try_from_secs_f64(seconds).ok()
}

/// 큰 화면에서 메모리를 아끼는 설정. 6016×3384에서 약 5GB가 2.2GB로 줄었다(파일은 조금 커진다).
fn memory_args(width: u32, height: u32) -> &'static [&'static str] {
    if is_large(width, height) {
        &[
            "-threads:v",
            "8",
            "-x264-params",
            "rc-lookahead=0:sync-lookahead=0",
        ]
    } else {
        &[]
    }
}

/// 원본 픽셀(BGRA)을 받아 임시 영상을 쓰는 FFmpeg.
pub(crate) struct Encoder {
    process: Process,
    input: ChildStdin,
}

impl Encoder {
    pub(crate) fn start(
        ffmpeg: &Path,
        (width, height): (u32, u32),
        fps: u32,
        crf: u8,
        temp: &Path,
    ) -> Result<Self, RecordError> {
        let mut command = FfmpegCommand::new_with_path(ffmpeg);
        command
            .args(["-n", "-f", "rawvideo", "-pix_fmt", "bgra"])
            .args(["-video_size", &format!("{width}x{height}")])
            .args(["-framerate", &fps.to_string(), "-i", "pipe:0", "-an"])
            // 홀수 크기는 1픽셀 줄이고, 화면 색이 바뀌지 않도록 BT.709로 변환한다.
            .args([
                "-vf",
                "crop=trunc(iw/2)*2:trunc(ih/2)*2:0:0,scale=out_color_matrix=bt709:out_range=tv,format=yuv420p",
            ])
            .args(["-c:v", "libx264", "-preset", "veryfast"])
            .args(memory_args(width, height))
            .args(["-crf", &crf.to_string()])
            .args(["-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709"])
            // 도중에 끊겨도 그때까지 읽을 수 있도록 2초마다 조각을 닫아 바로 쓴다.
            .args(["-g", &(fps * 2).to_string()])
            .args(["-movflags", "frag_keyframe+empty_moov", "-flush_packets", "1"])
            .args(["-f", "mp4"])
            .arg(temp);
        let mut process = Process::spawn(&mut command, None)?;
        let input = process
            .child
            .take_stdin()
            .ok_or_else(|| RecordError::Encoder("입력 통로가 없습니다".to_owned()))?;
        Ok(Self { process, input })
    }

    pub(crate) fn write(&mut self, data: &[u8]) -> Result<(), RecordError> {
        Ok(self.input.write_all(data)?)
    }

    pub(crate) fn finish(self) -> Result<(), RecordError> {
        drop(self.input);
        self.process.finish()
    }
}

/// 임시 영상을 다시 인코딩하지 않고 최종 MP4로 옮긴 뒤 임시 파일을 지운다. 옆에 임시 소리
/// 파일이 있으면 AAC로 바꿔 함께 넣는다.
///
/// 정상 종료뿐 아니라 비정상 종료로 남은 임시 파일을 되살릴 때도 쓴다.
/// 실패하면 임시 파일은 그대로 둔다.
pub fn recover(ffmpeg: &Path, temp: &Path, output: &Path) -> Result<(), RecordError> {
    remux(ffmpeg, temp, output, None)
}

/// [`recover`]와 같되 처리한 위치를 `progress`로 알린다.
pub(crate) fn remux(
    ffmpeg: &Path,
    temp: &Path,
    output: &Path,
    progress: Option<Progress>,
) -> Result<(), RecordError> {
    if output.exists() {
        return Err(RecordError::AlreadyExists(output.to_path_buf()));
    }
    let sounds: Vec<PathBuf> = audio_paths(temp)
        .into_iter()
        .filter(|path| std::fs::metadata(path).is_ok_and(|m| m.len() > 0))
        .collect();
    let mut command = FfmpegCommand::new_with_path(ffmpeg);
    command.args(["-n", "-i"]).arg(temp);
    for sound in &sounds {
        command
            .args(["-f", "s16le", "-ar", &RATE.to_string()])
            .args(["-ch_layout", "stereo", "-i"])
            .arg(sound);
    }
    match sounds.len() {
        0 => {
            command.args(["-map", "0", "-c", "copy"]);
        }
        count => {
            if count == 1 {
                command.args(["-map", "0:v", "-map", "1:a"]);
            } else {
                // 크기를 줄이지 않고 더한 뒤, 넘치는 부분만 눌러 찢어지는 소리를 막는다.
                command
                    .args(["-filter_complex", MIX])
                    .args(["-map", "0:v", "-map", "[sound]"]);
            }
            command.args(["-c:v", "copy", "-c:a", "aac", "-b:a", AUDIO_BITRATE]);
        }
    }
    command.args(["-movflags", "+faststart"]).arg(output);
    if let Err(e) = Process::spawn(&mut command, progress).and_then(Process::finish) {
        // 만들다 만 결과는 남기지 않는다. 없으면 지울 것도 없다.
        let _ = std::fs::remove_file(output);
        return Err(e);
    }
    discard(temp)?;
    Ok(())
}

/// 녹화의 임시 파일(영상과 소리)을 지운다. 영상 임시 파일이 없으면 오류다.
pub fn discard(temp: &Path) -> std::io::Result<()> {
    for sound in audio_paths(temp) {
        // 녹음하지 않은 소리는 없는 것이 정상이다.
        match std::fs::remove_file(sound) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    std::fs::remove_file(temp)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn large_screens_record_at_thirty_frames_at_most() {
        assert_eq!(frame_rate(6016, 3384, 60), 30);
        assert_eq!(frame_rate(6016, 3384, 15), 15);
        assert_eq!(frame_rate(3840, 2160, 60), 60);
        assert_eq!(frame_rate(3842, 2160, 60), 30);
        assert_eq!(frame_rate(1920, 1080, 60), 60);
    }

    #[test]
    fn only_larger_than_4k_saves_memory() {
        assert!(memory_args(1920, 1080).is_empty());
        assert!(memory_args(3840, 2160).is_empty());
        assert!(!memory_args(6016, 3384).is_empty());
    }

    #[test]
    fn reads_the_position_ffmpeg_reports() {
        assert_eq!(position("00:01:02.50"), Some(Duration::from_millis(62_500)));
        assert_eq!(position("N/A"), None);
    }
}
