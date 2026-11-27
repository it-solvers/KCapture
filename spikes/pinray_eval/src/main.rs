//! 시험 7: pinray로 영상 5초(MP4), 시스템 소리 5초, 스크린샷 크기를 확인한다.
use ffmpeg_sidecar::command::FfmpegCommand;
use m0::{rms, tone_coverage, tone_ratio, Res};
use pinray::{
    AudioCapture, AudioData, CaptureEvent, CaptureSession, FrameData, PixelFormat, SampleFormat,
    SourceId, VideoCaptureTarget,
};
use std::io::Write;
use std::process::Command;
use std::time::{Duration, Instant};

fn main() -> Res<()> {
    let audio_only = std::env::args().nth(1).as_deref() == Some("audio");
    let planar = std::env::args().nth(2).as_deref() == Some("planar");
    let mut player = Command::new("afplay").arg("out/s1_tone.wav").spawn()?;
    std::thread::sleep(Duration::from_secs(1));
    let mut session = CaptureSession::builder()
        .video_target(VideoCaptureTarget::Display(SourceId::new("auto")))
        .audio(AudioCapture::SystemMix)
        .pixel_format(PixelFormat::Bgra8888)
        .frame_rate(Some(30))
        .build()?;
    println!("백엔드: {:?}", session.backend_info());
    session.start()?;

    let mut audio: Vec<f32> = Vec::new();
    let mut raw: Vec<Vec<u8>> = Vec::new();
    let mut rate = 0;
    let mut latest: Option<Vec<u8>> = None;
    let mut size = (0, 0);
    let (mut videos, mut gaps, mut written) = (0u32, 0u32, 0u32);
    let mut ffmpeg = None;
    let begin = Instant::now();
    let mut start = Instant::now();
    while written < 150 || rate == 0 || audio.len() < rate as usize * 5 {
        if begin.elapsed() > Duration::from_secs(12) {
            break;
        }
        match session.next_event(Some(Duration::from_millis(10))) {
            Ok(CaptureEvent::Video(f)) => {
                videos += 1;
                if let FrameData::Host(data) = f.data {
                    size = (f.width, f.height);
                    let row = f.width as usize * 4;
                    let mut tight = Vec::with_capacity(row * f.height as usize);
                    for r in data.chunks_exact(f.stride as usize) {
                        tight.extend_from_slice(&r[..row]);
                    }
                    latest = Some(tight);
                }
            }
            Ok(CaptureEvent::Audio(f)) => {
                rate = f.sample_rate;
                if let AudioData::Interleaved(b) = &f.data {
                    // 형식 분석용으로 원본 바이트를 모은다.
                    raw.push(b.clone());
                }
                if f.sample_format != SampleFormat::F32 {
                    return Err(format!("다루지 않는 소리 형식: {:?}", f.sample_format).into());
                }
                let (bytes, step): (&[u8], usize) = match &f.data {
                    AudioData::Planar(p) => (p.first().ok_or("채널 없음")?, 1),
                    // 표시와 달리 앞 절반이 왼쪽, 뒤 절반이 오른쪽인지 `planar` 인자로 확인한다.
                    AudioData::Interleaved(b) if planar => (&b[..b.len() / 2], 1),
                    AudioData::Interleaved(b) => (&b[..], usize::from(f.channels.max(1))),
                };
                audio.extend(
                    bytes
                        .chunks_exact(4 * step)
                        .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])),
                );
            }
            Ok(CaptureEvent::Gap(_)) => gaps += 1,
            Ok(CaptureEvent::End) => break,
            // 제한 시간 안에 사건이 없으면 계속 돈다.
            Err(_) => {}
        }
        if audio_only {
            latest = None;
            written = 150;
        }
        let Some(frame) = latest.as_ref() else {
            continue;
        };
        if ffmpeg.is_none() {
            let mut child = FfmpegCommand::new()
                .args(["-y", "-f", "rawvideo", "-pix_fmt", "bgra"])
                .args(["-s", &format!("{}x{}", size.0, size.1), "-r", "30"])
                .args(["-i", "pipe:0", "-c:v", "libx264", "-preset", "veryfast"])
                .args(["-pix_fmt", "yuv420p", "out/s7_pinray.mp4"])
                .spawn()?;
            let stdin = child.take_stdin().ok_or("stdin 없음")?;
            let events = child.iter().map_err(|e| e.to_string())?;
            let drain = std::thread::spawn(move || events.for_each(drop));
            ffmpeg = Some((child, stdin, drain));
            start = Instant::now();
        }
        if let Some((_, stdin, _)) = ffmpeg.as_mut() {
            while written < 150 && start.elapsed().as_secs_f64() >= f64::from(written) / 30.0 {
                stdin.write_all(frame)?;
                written += 1;
            }
        }
    }
    let fed = start.elapsed().as_secs_f64();
    session.stop()?;
    player.kill()?;
    player.wait()?;
    if let Some((mut child, stdin, drain)) = ffmpeg {
        drop(stdin);
        println!("FFmpeg 종료: {}", child.wait()?);
        drain.join().map_err(|_| "출력 처리 실패")?;
    }
    let joined: Vec<u8> = raw.concat();
    std::fs::write("out/s7_audio_raw.bin", joined)?;
    println!(
        "소리 묶음 {}개, 첫 크기 {:?}바이트",
        raw.len(),
        raw.first().map(Vec::len)
    );
    audio.truncate(rate as usize * 5);
    println!("영상: 크기 {size:?}, 받은 프레임 {videos}, 저장 {written}장, {fed:.2}초, Gap {gaps}");
    println!(
        "소리: {rate}Hz, {:.3}초, RMS {:.5}, 997Hz 비율 {:.4}, 90% 이상 블록 {:.1}%",
        audio.len() as f64 / f64::from(rate.max(1)),
        rms(&audio),
        tone_ratio(&audio, f64::from(rate), 997.0),
        100.0 * tone_coverage(&audio, f64::from(rate), 997.0, 4_800, 0.9)
    );
    Ok(())
}
