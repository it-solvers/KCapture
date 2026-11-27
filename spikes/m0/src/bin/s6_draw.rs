//! 시험 6-다: 시험 창 영역 5초를 녹화하며 클릭 원을 직접 그리고, OS 내장 효과와 비교한다.
use ffmpeg_sidecar::command::FfmpegCommand;
use m0::panel::Panel;
use m0::{input, ripple, sck, Res};
use screencapturekit::cg::CGRect;
use screencapturekit::cm::{CMSampleBufferSCExt, SCFrameStatus};
use screencapturekit::prelude::*;
use std::io::Write;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const W: usize = 1200;
const H: usize = 800;
const FPS: u32 = 30;

type Latest = Arc<Mutex<Option<Arc<Vec<u8>>>>>;

struct Handler(Latest);

impl SCStreamOutputTrait for Handler {
    fn did_output_sample_buffer(&self, sample: CMSampleBuffer, kind: SCStreamOutputType) {
        if matches!(kind, SCStreamOutputType::Screen)
            && matches!(sample.frame_status(), Some(SCFrameStatus::Complete))
        {
            if let (Some((_, _, data)), Ok(mut l)) = (sck::frame_to_bgra(&sample), self.0.lock()) {
                *l = Some(Arc::new(data));
            }
        }
    }
}

/// 노란색(클릭 효과 색) 픽셀 수.
fn yellow(bgra: &[u8]) -> usize {
    bgra.as_chunks::<4>()
        .0
        .iter()
        .filter(|p| p[2] > 200 && p[1] > 90 && p[0] < 150)
        .count()
}

fn record(native: bool) -> Res<()> {
    let _panel = Panel::open(20, false)?;
    std::thread::sleep(Duration::from_millis(1500));
    let at = input::warp_to_panel()?;
    let (_, display) = sck::main_display()?;
    let filter = SCContentFilter::create()
        .with_display(&display)
        .with_excluding_windows(&[])
        .build()?;
    // 시험 창만 담도록 영역(점)을 잘라 픽셀 2배 크기로 받는다.
    let (left, top) = (400.0, at.y - 200.0);
    let mut config = SCStreamConfiguration::new()
        .with_source_rect(CGRect::new(left, top, 600.0, 400.0))
        .with_width(W as u32)
        .with_height(H as u32)
        .with_pixel_format(PixelFormat::BGRA)
        .with_shows_cursor(true)
        .with_minimum_frame_interval(&CMTime::new(1, FPS as i32));
    if native {
        config = config.with_shows_mouse_clicks(true)?;
    }
    let latest: Latest = Arc::default();
    let mut stream = SCStream::new(&filter, &config)?;
    stream.add_output_handler(Handler(latest.clone()), SCStreamOutputType::Screen)?;
    stream.start_capture()?;
    std::thread::sleep(Duration::from_millis(500));

    let name = if native { "native" } else { "drawn" };
    let path = format!("out/s6_{name}.mp4");
    let mut ffmpeg = FfmpegCommand::new()
        .args(["-y", "-f", "rawvideo", "-pix_fmt", "bgra", "-s", "1200x800"])
        .args(["-r", "30", "-i", "pipe:0", "-c:v", "libx264"])
        .args(["-preset", "veryfast", "-pix_fmt", "yuv420p", &path])
        .spawn()?;
    let mut stdin = ffmpeg.take_stdin().ok_or("stdin 없음")?;
    let events = ffmpeg.iter().map_err(|e| e.to_string())?;
    let drain = std::thread::spawn(move || events.for_each(drop));

    let clicker = std::thread::spawn(move || -> Result<(), String> {
        for (i, right) in [false, true, false].into_iter().enumerate() {
            std::thread::sleep(Duration::from_millis(if i == 0 { 1000 } else { 1340 }));
            input::click(at, right).map_err(|e| e.to_string())?;
        }
        Ok(())
    });

    let start = Instant::now();
    let mut was = [false; 2];
    let mut clicks: Vec<(f64, f64, f64)> = Vec::new();
    let mut yellow_frames = Vec::new();
    let mut frame_no = 0;
    while frame_no < FPS * 5 {
        // 5ms마다 버튼을 확인하고, 프레임 시각이 되면 한 장을 보낸다.
        let now = start.elapsed().as_secs_f64();
        for (button, prev) in was.iter_mut().enumerate() {
            let down = input::button_down(button as u32);
            if down && !*prev {
                let p = input::cursor_position()?;
                clicks.push((now, (p.x - left) * 2.0, (p.y - top) * 2.0));
            }
            *prev = down;
        }
        if now < f64::from(frame_no) / f64::from(FPS) {
            std::thread::sleep(Duration::from_millis(5));
            continue;
        }
        let shared = latest
            .lock()
            .map_err(|_| "잠금 실패")?
            .clone()
            .ok_or("프레임 없음")?;
        let mut frame = shared.to_vec();
        if !native {
            for &(t, x, y) in &clicks {
                ripple::draw(&mut frame, W, H, x, y, now - t, 2.0);
            }
        }
        if yellow(&frame) > 200 || (native && frame != *shared) {
            yellow_frames.push(frame_no);
        }
        stdin.write_all(&frame)?;
        frame_no += 1;
    }
    clicker.join().map_err(|_| "클릭 스레드 실패")??;
    stream.stop_capture()?;
    drop(stdin);
    let status = ffmpeg.wait()?;
    drain.join().map_err(|_| "출력 처리 실패")?;
    println!("== {name}: {path}, FFmpeg {status}");
    println!(
        "감지한 클릭: {:?}",
        clicks
            .iter()
            .map(|c| format!("{:.2}초 ({:.0},{:.0})", c.0, c.1, c.2))
            .collect::<Vec<_>>()
    );
    if !native {
        println!("노란 원이 그려진 프레임 번호: {yellow_frames:?}");
    }
    Ok(())
}

fn main() -> Res<()> {
    std::fs::create_dir_all("out")?;
    record(false)?;
    record(true)
}
