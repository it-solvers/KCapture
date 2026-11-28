//! FFmpeg를 별도 프로그램으로 실행한다.

use std::collections::VecDeque;
use std::env;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ChildStdin;
use std::thread::{self, JoinHandle};

use ffmpeg_sidecar::child::FfmpegChild;
use ffmpeg_sidecar::command::FfmpegCommand;
use ffmpeg_sidecar::event::{FfmpegEvent, LogLevel};
use kcapture_core::settings::VideoQuality;

use crate::RecordError;

/// 오류 안내에 남기는 마지막 줄 수.
const KEPT_LINES: usize = 4;

/// 이보다 큰 화면(4K)은 장면 한 장이 커서, 인코더가 쌓아 두는 장면 수를 줄인다.
const LARGE_PIXELS: u64 = 3840 * 2160;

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
    fn spawn(command: &mut FfmpegCommand) -> Result<Self, RecordError> {
        let mut child = command.spawn()?;
        let events = child
            .iter()
            .map_err(|e| RecordError::Encoder(e.to_string()))?;
        let errors = thread::spawn(move || {
            let mut lines = VecDeque::new();
            for event in events {
                if let FfmpegEvent::Log(LogLevel::Error | LogLevel::Fatal, line)
                | FfmpegEvent::Error(line) = event
                {
                    lines.push_back(line);
                    if lines.len() > KEPT_LINES {
                        lines.pop_front();
                    }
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

/// 큰 화면에서 메모리를 아끼는 설정. 6016×3384에서 약 5GB가 2.2GB로 줄었다(파일은 조금 커진다).
fn memory_args(width: u32, height: u32) -> &'static [&'static str] {
    if u64::from(width) * u64::from(height) > LARGE_PIXELS {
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
        let mut process = Process::spawn(&mut command)?;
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

/// 임시 영상을 다시 인코딩하지 않고 최종 MP4로 옮긴 뒤 임시 파일을 지운다.
///
/// 정상 종료뿐 아니라 비정상 종료로 남은 임시 파일을 되살릴 때도 쓴다.
/// 실패하면 임시 파일은 그대로 둔다.
pub fn recover(ffmpeg: &Path, temp: &Path, output: &Path) -> Result<(), RecordError> {
    if output.exists() {
        return Err(RecordError::AlreadyExists(output.to_path_buf()));
    }
    let mut command = FfmpegCommand::new_with_path(ffmpeg);
    command
        .args(["-n", "-i"])
        .arg(temp)
        .args(["-map", "0", "-c", "copy", "-movflags", "+faststart"])
        .arg(output);
    if let Err(e) = Process::spawn(&mut command).and_then(Process::finish) {
        // 만들다 만 결과는 남기지 않는다. 없으면 지울 것도 없다.
        let _ = std::fs::remove_file(output);
        return Err(e);
    }
    std::fs::remove_file(temp)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_larger_than_4k_saves_memory() {
        assert!(memory_args(1920, 1080).is_empty());
        assert!(memory_args(3840, 2160).is_empty());
        assert!(!memory_args(6016, 3384).is_empty());
    }
}
