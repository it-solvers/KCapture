//! 함께 둔 FFmpeg로 실제 화면을 MP4로 만드는 시험. FFmpeg 인자는 `crates/record`와 같다.

use std::io::Write;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use windows_capture::capture::{Context, GraphicsCaptureApiHandler};
use windows_capture::frame::Frame;
use windows_capture::graphics_capture_api::InternalCaptureControl;
use windows_capture::monitor::Monitor;
use windows_capture::settings::{
    ColorFormat, CursorCaptureSettings, DirtyRegionSettings, DrawBorderSettings,
    MinimumUpdateIntervalSettings, SecondaryWindowSettings, Settings,
};

type Res<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;
type Latest = Arc<Mutex<Option<(u32, u32, Vec<u8>)>>>;

/// 검은 창이 새로 뜨지 않게 하는 윈도우 실행 옵션.
const NO_WINDOW: u32 = 0x0800_0000;
const SECONDS: u32 = 10;
const FPS: u32 = 30;

struct Keep(Latest);

impl GraphicsCaptureApiHandler for Keep {
    type Flags = Latest;
    type Error = Box<dyn std::error::Error + Send + Sync>;

    fn new(context: Context<Self::Flags>) -> Result<Self, Self::Error> {
        Ok(Self(context.flags))
    }

    fn on_frame_arrived(
        &mut self,
        frame: &mut Frame,
        _control: InternalCaptureControl,
    ) -> Result<(), Self::Error> {
        let (width, height) = (frame.width(), frame.height());
        let buffer = frame.buffer()?;
        let mut packed = Vec::new();
        let data = buffer.as_nopadding_buffer(&mut packed).to_vec();
        *self.0.lock().map_err(|_| "잠금 실패")? = Some((width, height, data));
        Ok(())
    }
}

fn encoder(ffmpeg: &Path, width: u32, height: u32, output: &Path) -> Res<Child> {
    Ok(Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "bgra"])
        .args(["-video_size", &format!("{width}x{height}")])
        .args(["-framerate", &FPS.to_string(), "-i", "pipe:0", "-an"])
        .args([
            "-vf",
            "crop=trunc(iw/2)*2:trunc(ih/2)*2:0:0,scale=out_color_matrix=bt709:out_range=tv,format=yuv420p",
        ])
        .args(["-c:v", "libx264", "-preset", "veryfast", "-crf", "23"])
        .args(["-g", &(FPS * 2).to_string()])
        .args(["-movflags", "frag_keyframe+empty_moov", "-flush_packets", "1", "-f", "mp4"])
        .arg(output)
        .stdin(Stdio::piped())
        .creation_flags(NO_WINDOW)
        .spawn()?)
}

fn finish(mut child: Child) -> Res<()> {
    drop(child.stdin.take());
    let status = child.wait()?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("FFmpeg 종료 상태 {status}").into())
    }
}

fn describe(ffprobe: &Path, file: &Path) -> Res<String> {
    let out = Command::new(ffprobe)
        .args(["-v", "error", "-show_entries"])
        .arg("stream=codec_name,width,height,nb_frames:format=duration")
        .args(["-of", "compact=p=0:nk=0"])
        .arg(file)
        .creation_flags(NO_WINDOW)
        .output()?;
    Ok(String::from_utf8_lossy(&out.stdout)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" / "))
}

/// 주 모니터를 10초 동안 30프레임으로 저장하고, 소리 파일을 AAC로 합친다.
pub fn record(tools: &Path, results: &Path) -> Res<(bool, String)> {
    let (ffmpeg, ffprobe) = (tools.join("ffmpeg.exe"), tools.join("ffprobe.exe"));
    let latest: Latest = Arc::default();
    let control = Keep::start_free_threaded(Settings::new(
        Monitor::primary()?,
        CursorCaptureSettings::Default,
        DrawBorderSettings::Default,
        SecondaryWindowSettings::Default,
        MinimumUpdateIntervalSettings::Default,
        DirtyRegionSettings::Default,
        ColorFormat::Bgra8,
        Arc::clone(&latest),
    ))?;
    let wait = Instant::now();
    let (width, height) = loop {
        if let Some(f) = latest.lock().map_err(|_| "잠금 실패")?.as_ref() {
            break (f.0, f.1);
        }
        if wait.elapsed() > Duration::from_secs(5) {
            return Err("장면이 오지 않음".into());
        }
        thread::sleep(Duration::from_millis(20));
    };
    let temp = results.join("screen-temp.mp4");
    let mut child = encoder(&ffmpeg, width, height, &temp)?;
    let mut input = child.stdin.take().ok_or("입력 통로 없음")?;
    let start = Instant::now();
    let mut late = 0;
    for index in 0..SECONDS * FPS {
        let due = Duration::from_secs_f64(f64::from(index) / f64::from(FPS));
        match due.checked_sub(start.elapsed()) {
            Some(rest) => thread::sleep(rest),
            None if start.elapsed() - due > Duration::from_millis(100) => late += 1,
            None => {}
        }
        let frame = latest.lock().map_err(|_| "잠금 실패")?;
        if let Some(f) = frame.as_ref() {
            input.write_all(&f.2)?;
        }
    }
    drop(input);
    let wrote = start.elapsed().as_secs_f64();
    finish(child)?;
    control.stop()?;

    // 1초에 48,000번, 2채널 440Hz 소리 10초.
    let sound: Vec<u8> = (0..48_000 * SECONDS)
        .flat_map(|i| {
            let v =
                ((std::f64::consts::TAU * 440.0 * f64::from(i) / 48_000.0).sin() * 3000.0) as i16;
            [v, v].into_iter().flat_map(i16::to_le_bytes)
        })
        .collect();
    let pcm = results.join("sound.pcm");
    std::fs::write(&pcm, sound)?;
    let output = results.join("screen.mp4");
    let status = Command::new(&ffmpeg)
        .args(["-v", "error", "-y", "-i"])
        .arg(&temp)
        .args(["-f", "s16le", "-ar", "48000", "-ch_layout", "stereo", "-i"])
        .arg(&pcm)
        .args([
            "-map", "0:v", "-map", "1:a", "-c:v", "copy", "-c:a", "aac", "-b:a", "160k",
        ])
        .args(["-movflags", "+faststart"])
        .arg(&output)
        .creation_flags(NO_WINDOW)
        .status()?;
    // 보낼 필요가 없는 중간 파일은 지운다.
    std::fs::remove_file(temp)?;
    std::fs::remove_file(pcm)?;
    let info = describe(&ffprobe, &output)?;
    Ok((
        status.success() && late == 0,
        format!(
            "{width}x{height}, 장면 {}장을 {wrote:.2}초에 보냄, 0.1초 넘게 늦은 장면 {late}장, {info}",
            SECONDS * FPS
        ),
    ))
}

/// 1920×1080 장면 300장을 가능한 한 빨리 압축해 초당 장면 수를 잰다.
pub fn speed(tools: &Path, results: &Path) -> Res<(bool, String)> {
    let (width, height, frames) = (1920u32, 1080u32, 300u32);
    let size = (width * height * 4) as usize;
    // 장면마다 내용이 움직이도록 큰 무늬를 만들어 시작 위치를 옮긴다.
    let pattern: Vec<u8> = (0..size * 2)
        .map(|i| ((i / 4 % width as usize / 8) ^ (i / 4 / width as usize / 8)) as u8)
        .collect();
    let output = results.join("speed.mp4");
    let start = Instant::now();
    let mut child = encoder(&tools.join("ffmpeg.exe"), width, height, &output)?;
    let mut input = child.stdin.take().ok_or("입력 통로 없음")?;
    for i in 0..frames as usize {
        let from = i * 4 * 4;
        input.write_all(&pattern[from..from + size])?;
    }
    drop(input);
    finish(child)?;
    let rate = f64::from(frames) / start.elapsed().as_secs_f64();
    std::fs::remove_file(output)?;
    Ok((
        rate >= f64::from(FPS),
        format!("1920x1080을 초당 {rate:.1}장 압축 (30 이상이면 30프레임 녹화 가능)"),
    ))
}
