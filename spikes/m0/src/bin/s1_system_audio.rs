//! 시험 1: 시스템 소리 5초를 녹음하고 시험음이 담겼는지 판정한다.
use m0::{rms, tone_coverage, tone_ratio, Res};
use screencapturekit::prelude::*;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const RATE: u32 = 48_000;
const TONE: f64 = 997.0;
const TONE_RIGHT: f64 = 1499.0;
const SECONDS: u32 = 5;

#[derive(Default)]
struct Collected {
    left: Vec<f32>,
    first_pts: Option<f64>,
    right: Vec<f32>,
    format: Option<String>,
    problems: u32,
}

struct Handler(Arc<Mutex<Collected>>);

impl SCStreamOutputTrait for Handler {
    fn did_output_sample_buffer(&self, sample: CMSampleBuffer, kind: SCStreamOutputType) {
        if !matches!(kind, SCStreamOutputType::Audio) {
            return;
        }
        let Ok(mut c) = self.0.lock() else { return };
        let Some(desc) = sample.format_description() else {
            c.problems += 1;
            return;
        };
        let Ok(list) = sample.audio_buffer_list() else {
            c.problems += 1;
            return;
        };
        if c.format.is_none() {
            c.format = Some(format!(
                "rate={:?} channels={:?} bits={:?} float={} buffers={}",
                desc.audio_sample_rate(),
                desc.audio_channel_count(),
                desc.audio_bits_per_channel(),
                desc.audio_is_float(),
                list.num_buffers()
            ));
            c.first_pts = sample.presentation_timestamp().as_seconds();
        }
        let Some(buf) = list.get(0) else {
            c.problems += 1;
            return;
        };
        if !desc.audio_is_float() || desc.audio_bits_per_channel() != Some(32) {
            c.problems += 1;
            return;
        }
        // 비교차 형식이면 두 번째 버퍼가 오른쪽 채널이다.
        if let Some(r) = list.get(1) {
            for f in r.data().as_chunks::<4>().0 {
                c.right.push(f32::from_le_bytes([f[0], f[1], f[2], f[3]]));
            }
        }
        let step = 4 * buf.number_channels.max(1) as usize;
        for f in buf.data().chunks_exact(step) {
            c.left.push(f32::from_le_bytes([f[0], f[1], f[2], f[3]]));
        }
    }
}

fn write_wav(path: &str, samples: &[f32]) -> Res<()> {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: RATE,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut w = hound::WavWriter::create(path, spec)?;
    for &s in samples {
        w.write_sample(s)?;
    }
    w.finalize()?;
    Ok(())
}

fn main() -> Res<()> {
    std::fs::create_dir_all("out")?;
    // 좌우를 구분할 수 있게 왼쪽 997Hz, 오른쪽 1499Hz인 스테레오 시험음을 만든다.
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: RATE,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut w = hound::WavWriter::create("out/s1_tone.wav", spec)?;
    for i in 0..RATE * (SECONDS + 4) {
        for freq in [TONE, TONE_RIGHT] {
            let t = std::f64::consts::TAU * freq * f64::from(i) / f64::from(RATE);
            w.write_sample((0.15 * t.sin()) as f32)?;
        }
    }
    w.finalize()?;

    let content = SCShareableContent::get()?;
    let display = content.displays().into_iter().next().ok_or("모니터 없음")?;
    let filter = SCContentFilter::create()
        .with_display(&display)
        .with_excluding_windows(&[])
        .build()?;
    let config = SCStreamConfiguration::new()
        .with_width(320)
        .with_height(180)
        .with_captures_audio(true)
        .with_sample_rate(RATE as i32)
        .with_channel_count(2);

    let data = Arc::new(Mutex::new(Collected::default()));
    let mut stream = SCStream::new(&filter, &config)?;
    stream.add_output_handler(Handler(data.clone()), SCStreamOutputType::Audio)?;

    let mut player = Command::new("afplay").arg("out/s1_tone.wav").spawn()?;
    std::thread::sleep(Duration::from_secs(1));
    stream.start_capture()?;
    let want = (RATE * SECONDS) as usize;
    let started = Instant::now();
    // 5초 분량이 모이거나 8초가 지나면 멈춘다.
    while started.elapsed() < Duration::from_secs(8) {
        if data.lock().map_err(|_| "잠금 실패")?.left.len() >= want {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let wall = started.elapsed().as_secs_f64();
    stream.stop_capture()?;
    player.kill()?;
    player.wait()?;

    let c = data.lock().map_err(|_| "잠금 실패")?;
    let samples = &c.left[..c.left.len().min(want)];
    write_wav("out/s1_system_audio.wav", samples)?;
    println!("형식: {:?}", c.format);
    println!("해석 실패 버퍼: {}", c.problems);
    println!(
        "녹음 길이: {:.3}초 (벽시계 {:.3}초)",
        samples.len() as f64 / f64::from(RATE),
        wall
    );
    println!(
        "오른쪽 채널 1499Hz 비율: {:.4}",
        tone_ratio(&c.right, f64::from(RATE), TONE_RIGHT)
    );
    println!("RMS: 왼쪽 {:.5}, 오른쪽 {:.5}", rms(samples), rms(&c.right));
    println!(
        "997Hz 비율(전체): {:.4}",
        tone_ratio(samples, f64::from(RATE), TONE)
    );
    println!(
        "997Hz가 90% 이상인 0.1초 블록: {:.1}%",
        100.0 * tone_coverage(samples, f64::from(RATE), TONE, 4_800, 0.9)
    );
    Ok(())
}
