//! 시험 5: 영상 5초를 FFmpeg 파이프로 MP4에 저장한다. 인자: `full`, `1080p`, `static`.
use ffmpeg_sidecar::command::FfmpegCommand;
use m0::panel::Panel;
use m0::{sck, Res};
use screencapturekit::cm::{CMSampleBufferSCExt, SCFrameStatus};
use screencapturekit::prelude::*;
use std::io::Write;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const FPS: u32 = 30;
const FRAMES: u32 = FPS * 5;

#[derive(Default)]
struct Latest {
    bgra: Option<Arc<Vec<u8>>>,
    complete: u32,
    other: u32,
}

struct Handler(Arc<Mutex<Latest>>);

impl SCStreamOutputTrait for Handler {
    fn did_output_sample_buffer(&self, sample: CMSampleBuffer, kind: SCStreamOutputType) {
        if !matches!(kind, SCStreamOutputType::Screen) {
            return;
        }
        let complete = matches!(sample.frame_status(), Some(SCFrameStatus::Complete));
        let frame = complete.then(|| sck::frame_to_bgra(&sample)).flatten();
        let Ok(mut l) = self.0.lock() else { return };
        match frame {
            Some((_, _, data)) => {
                l.complete += 1;
                l.bgra = Some(Arc::new(data));
            }
            None => l.other += 1,
        }
    }
}

fn main() -> Res<()> {
    std::fs::create_dir_all("out")?;
    let mode = std::env::args().nth(1).unwrap_or_else(|| "1080p".into());
    let (content, display) = sck::main_display()?;
    let screen = core_graphics::display::CGDisplay::main()
        .display_mode()
        .ok_or("화면 모드 조회 실패")?;

    // static: 움직이지 않는 시험 창 하나만 캡처해 프레임 전달 횟수를 본다.
    let mut _panel = None;
    let (filter, w, h) = if mode == "static" {
        let panel = Panel::open(20, false)?;
        std::thread::sleep(Duration::from_millis(1500));
        let content = screencapturekit::shareable_content::SCShareableContent::get()?;
        let win = content
            .windows()
            .into_iter()
            .find(|x| x.window_id() == panel.window_id)
            .ok_or("시험 창 없음")?;
        _panel = Some(panel);
        let f = SCContentFilter::create().with_window(&win).build()?;
        (f, 1200, 800)
    } else {
        drop(content);
        let f = SCContentFilter::create()
            .with_display(&display)
            .with_excluding_windows(&[])
            .build()?;
        if mode == "full" {
            (f, screen.pixel_width() as u32, screen.pixel_height() as u32)
        } else {
            (f, 1920, 1080)
        }
    };
    // H.264 yuv420p는 짝수 크기가 필요하다.
    let (w, h) = (w & !1, h & !1);
    let config = SCStreamConfiguration::new()
        .with_width(w)
        .with_height(h)
        .with_pixel_format(PixelFormat::BGRA)
        .with_shows_cursor(mode != "static")
        .with_minimum_frame_interval(&CMTime::new(1, FPS as i32));

    let latest = Arc::new(Mutex::new(Latest::default()));
    let mut stream = SCStream::new(&filter, &config)?;
    stream.add_output_handler(Handler(latest.clone()), SCStreamOutputType::Screen)?;
    stream.start_capture()?;
    let wait = Instant::now();
    while latest.lock().map_err(|_| "잠금 실패")?.bgra.is_none() {
        if wait.elapsed() > Duration::from_secs(5) {
            return Err("첫 프레임이 오지 않음".into());
        }
        std::thread::sleep(Duration::from_millis(5));
    }

    let path = format!("out/s5_{mode}.mp4");
    let mut ffmpeg = FfmpegCommand::new()
        .args(["-y", "-f", "rawvideo", "-pix_fmt", "bgra"])
        .args(["-s", &format!("{w}x{h}"), "-r", &FPS.to_string()])
        .args(["-i", "pipe:0", "-c:v", "libx264", "-preset", "veryfast"])
        .args(["-pix_fmt", "yuv420p", &path])
        .spawn()?;
    let mut stdin = ffmpeg.take_stdin().ok_or("stdin 없음")?;
    // FFmpeg의 상태 출력을 비워 파이프가 막히지 않게 한다.
    let events = ffmpeg.iter().map_err(|e| e.to_string())?;
    let drain = std::thread::spawn(move || events.for_each(drop));

    let start = Instant::now();
    let before = latest.lock().map_err(|_| "잠금 실패")?.complete;
    let mut late = 0;
    for i in 0..FRAMES {
        let due = Duration::from_secs_f64(f64::from(i) / f64::from(FPS));
        match due.checked_sub(start.elapsed()) {
            Some(d) => std::thread::sleep(d),
            None if start.elapsed() - due > Duration::from_secs_f64(1.0 / f64::from(FPS)) => {
                late += 1
            }
            None => {}
        }
        let frame = latest
            .lock()
            .map_err(|_| "잠금 실패")?
            .bgra
            .clone()
            .ok_or("프레임 없음")?;
        stdin.write_all(&frame)?;
    }
    let fed = start.elapsed().as_secs_f64();
    let (complete, other) = {
        let l = latest.lock().map_err(|_| "잠금 실패")?;
        (l.complete - before, l.other)
    };
    stream.stop_capture()?;
    drop(stdin);
    let status = ffmpeg.wait()?;
    drain.join().map_err(|_| "출력 처리 실패")?;
    println!("{mode}: {w}x{h}, FFmpeg 종료 {status}");
    println!("  입력 {FRAMES}장에 걸린 시간 {fed:.2}초, 33ms 넘게 늦은 장 {late}");
    println!("  새 화면 프레임 {complete}장, 그 밖의 상태 알림 {other}건");
    println!(
        "  마무리까지 {:.2}초, 저장 {path}",
        start.elapsed().as_secs_f64()
    );
    Ok(())
}
