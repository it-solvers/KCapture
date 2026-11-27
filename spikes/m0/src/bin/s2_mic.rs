//! 시험 2: 마이크 5초 녹음. 인자 `sck`(macOS 15 이상 방식) 또는 `cpal`(대안).
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use m0::{rms, Res};
use screencapturekit::prelude::*;
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Default)]
struct Collected {
    samples: Vec<f32>,
    rate: u32,
    format: String,
    problems: u32,
}

struct Handler(Arc<Mutex<Collected>>);

impl SCStreamOutputTrait for Handler {
    fn did_output_sample_buffer(&self, sample: CMSampleBuffer, kind: SCStreamOutputType) {
        if !matches!(kind, SCStreamOutputType::Microphone) {
            return;
        }
        let Ok(mut c) = self.0.lock() else { return };
        let (Some(desc), Ok(list)) = (sample.format_description(), sample.audio_buffer_list())
        else {
            c.problems += 1;
            return;
        };
        let Some(buf) = list.get(0) else {
            c.problems += 1;
            return;
        };
        let bits = desc.audio_bits_per_channel();
        let float = desc.audio_is_float();
        let channels = buf.number_channels.max(1) as usize;
        c.rate = desc.audio_sample_rate().unwrap_or(0.0) as u32;
        c.format = format!(
            "bits={bits:?} float={float} channels={:?} buffers={}",
            desc.audio_channel_count(),
            list.num_buffers()
        );
        // 첫 번째 채널만 저장한다.
        match (float, bits) {
            (true, Some(32)) => {
                for f in buf.data().chunks_exact(4 * channels) {
                    c.samples.push(f32::from_le_bytes([f[0], f[1], f[2], f[3]]));
                }
            }
            (false, Some(16)) => {
                for f in buf.data().chunks_exact(2 * channels) {
                    c.samples
                        .push(f32::from(i16::from_le_bytes([f[0], f[1]])) / 32768.0);
                }
            }
            _ => c.problems += 1,
        }
    }
}

fn record_sck(data: &Arc<Mutex<Collected>>) -> Res<()> {
    let content = SCShareableContent::get()?;
    let display = content.displays().into_iter().next().ok_or("모니터 없음")?;
    let filter = SCContentFilter::create()
        .with_display(&display)
        .with_excluding_windows(&[])
        .build()?;
    let config = SCStreamConfiguration::new()
        .with_width(320)
        .with_height(180)
        .with_captures_microphone(true)?;
    let mut stream = SCStream::new(&filter, &config)?;
    stream.add_output_handler(Handler(data.clone()), SCStreamOutputType::Microphone)?;
    stream.start_capture()?;
    std::thread::sleep(Duration::from_secs(5));
    stream.stop_capture()?;
    Ok(())
}

fn record_cpal(data: &Arc<Mutex<Collected>>) -> Res<()> {
    let device = cpal::default_host()
        .default_input_device()
        .ok_or("입력 장치 없음")?;
    let config = device.default_input_config()?;
    if config.sample_format() != cpal::SampleFormat::F32 {
        return Err(format!("시험 코드가 다루지 않는 형식: {}", config.sample_format()).into());
    }
    let channels = usize::from(config.channels().max(1));
    {
        let mut c = data.lock().map_err(|_| "잠금 실패")?;
        c.rate = config.sample_rate().0;
        c.format = format!("{config:?}");
    }
    let sink = data.clone();
    let stream = device.build_input_stream(
        &config.into(),
        move |input: &[f32], _: &cpal::InputCallbackInfo| {
            if let Ok(mut c) = sink.lock() {
                c.samples.extend(input.iter().step_by(channels));
            }
        },
        |e| eprintln!("스트림 오류: {e}"),
        None,
    )?;
    stream.play()?;
    std::thread::sleep(Duration::from_secs(5));
    Ok(())
}

fn main() -> Res<()> {
    let mode = std::env::args().nth(1).unwrap_or_else(|| "sck".into());
    let data = Arc::new(Mutex::new(Collected::default()));
    println!("녹음 시작({mode}). 5초 동안 말해 주세요.");
    match mode.as_str() {
        "sck" => record_sck(&data)?,
        "cpal" => record_cpal(&data)?,
        _ => return Err("인자는 sck 또는 cpal".into()),
    }
    let c = data.lock().map_err(|_| "잠금 실패")?;
    if c.samples.is_empty() {
        return Err(format!("소리 데이터 없음 (해석 실패 {})", c.problems).into());
    }
    let path = format!("out/s2_mic_{mode}.wav");
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: c.rate,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut w = hound::WavWriter::create(&path, spec)?;
    for &s in &c.samples {
        w.write_sample(s)?;
    }
    w.finalize()?;
    println!("형식: {} / {}Hz", c.format, c.rate);
    println!("해석 실패 버퍼: {}", c.problems);
    println!("길이: {:.3}초", c.samples.len() as f64 / f64::from(c.rate));
    println!("RMS: {:.6}", rms(&c.samples));
    println!("저장: {path}");
    Ok(())
}
