//! 화면 수집과 인코딩을 따로 돌리는 녹화기.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use kcapture_audio::AudioSource;
use kcapture_capture::FrameSource;
use kcapture_core::Frame;

use crate::RecordError;
use crate::decor::{Decorator, PointerSource, RippleSize};
use crate::ffmpeg::{Encoder, remux};
use crate::pacer::Pacer;
use crate::sound::{Track, audio_path};

/// 첫 화면을 기다리는 시간.
const FIRST_FRAME_WAIT: Duration = Duration::from_secs(5);
/// 새 화면을 한 번 기다리는 시간. 끝내기를 알아차리는 간격이다.
const SOURCE_WAIT: Duration = Duration::from_millis(100);
/// 일시정지 중 수집 오류를 확인하는 간격.
const PAUSED_WAIT: Duration = Duration::from_millis(100);

/// 장면에 그려 넣을 마우스.
pub struct Overlay {
    /// 마우스 상태를 알려 주는 곳.
    pub pointer: Box<dyn PointerSource>,
    /// 클릭 원의 크기.
    pub ripple: RippleSize,
}

/// 녹화 설정.
#[derive(Debug, Clone)]
pub struct Options {
    /// FFmpeg 실행 파일([`crate::find_ffmpeg`]).
    pub ffmpeg: PathBuf,
    /// 1초에 넣는 장면 수.
    pub fps: u32,
    /// 화질 값([`crate::crf`]).
    pub crf: u8,
    /// 녹화 중에 쓰는 임시 파일([`crate::temp_path`]).
    pub temp: PathBuf,
    /// 끝낸 뒤 저장할 파일.
    pub output: PathBuf,
}

/// 녹화 진행 상태.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Status {
    /// 일시정지를 뺀 녹화 시간.
    pub elapsed: Duration,
    /// 일시정지 중인지 여부.
    pub paused: bool,
    /// 영상에 넣은 장면 수.
    pub frames: u64,
    /// 제때 넣지 못해 앞 장면을 반복해 채운 수.
    pub late: u64,
    /// 끝낸 뒤 저장하는 중이면 진행한 정도(%).
    pub finishing: Option<u8>,
}

/// 녹화 결과.
#[derive(Debug, Clone)]
pub struct Outcome {
    /// 저장한 파일.
    pub path: PathBuf,
    /// 영상 길이.
    pub duration: Duration,
    /// 마지막 상태.
    pub status: Status,
    /// 사용자가 끝낸 것이 아니라 문제가 생겨 멈췄으면 그 이유. 그때까지의 영상은 저장했다.
    pub interrupted: Option<String>,
    /// 소리를 녹음하던 중에 끊겼으면 그 이유. 영상은 끝까지 녹화했다.
    pub sound_lost: Option<String>,
}

#[derive(Debug, Clone)]
enum Control {
    Pause,
    Resume,
    Stop,
    Interrupt(String),
}

/// 수집 쪽이 바꾸고 인코딩 쪽이 가져가는 자리.
struct Latest {
    /// 아직 가져가지 않은 가장 최근 화면.
    frame: Option<Frame>,
    error: Option<String>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// 진행 중인 녹화. 버리면 그때까지를 저장하고 끝난다.
pub struct Recorder {
    control: Sender<Control>,
    status: Arc<Mutex<Status>>,
    worker: JoinHandle<Result<Outcome, RecordError>>,
}

impl Recorder {
    /// 첫 화면을 받아 크기를 정하고 녹화를 시작한다. `sound`가 있으면 소리를 함께 녹음하고,
    /// `overlay`가 있으면 장면에 마우스를 그린다.
    pub fn start(
        mut source: Box<dyn FrameSource>,
        sound: Option<Box<dyn AudioSource>>,
        options: Options,
        overlay: Option<Overlay>,
    ) -> Result<Self, RecordError> {
        let deadline = Instant::now() + FIRST_FRAME_WAIT;
        let first = loop {
            if let Some(frame) = source.next_frame(SOURCE_WAIT)? {
                break frame;
            }
            if Instant::now() >= deadline {
                return Err(RecordError::NoFrame);
            }
        };
        let size = (first.width(), first.height());
        if size.0 < 2 || size.1 < 2 {
            return Err(RecordError::TooSmall);
        }
        if options.output.exists() {
            return Err(RecordError::AlreadyExists(options.output));
        }
        for path in [&options.temp, &options.output] {
            if let Some(folder) = path.parent() {
                fs::create_dir_all(folder)?;
            }
        }
        let sound_file = audio_path(&options.temp);
        let track = match sound {
            Some(sound) => Some(Track::create(sound, &sound_file)?),
            None => {
                // 같은 이름의 지난 소리가 남아 있으면 이번 영상에 섞이지 않게 한다.
                match fs::remove_file(&sound_file) {
                    Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
                    _ => None,
                }
            }
        };
        let encoder = Encoder::start(
            &options.ffmpeg,
            size,
            options.fps,
            options.crf,
            &options.temp,
        )?;
        let latest = Arc::new(Mutex::new(Latest {
            frame: None,
            error: None,
        }));
        let done = Arc::new(AtomicBool::new(false));
        let collector = {
            let (latest, done) = (Arc::clone(&latest), Arc::clone(&done));
            thread::spawn(move || collect(source, size, &latest, &done))
        };
        let (control, receiver) = channel();
        let status = Arc::new(Mutex::new(Status::default()));
        let shared = Arc::clone(&status);
        let worker = thread::spawn(move || {
            let decorator = overlay.map(|o| Decorator::new(o.pointer, o.ripple));
            let pictures = Pictures {
                current: first,
                latest: &latest,
                decorator,
            };
            let mut track = track;
            let interrupted = encode(
                encoder,
                &options,
                &receiver,
                pictures,
                track.as_mut(),
                &shared,
            );
            done.store(true, Ordering::SeqCst);
            // 수집 스레드는 화면 수집을 끝낸 뒤 돌아온다.
            let _ = collector.join();
            finish(options, track, &shared, interrupted)
        });
        Ok(Self {
            control,
            status,
            worker,
        })
    }

    /// 잠시 멈춘다. 멈춘 시간은 영상에 들어가지 않는다.
    pub fn pause(&self) {
        // 이미 끝난 녹화면 받는 쪽이 없어도 된다.
        let _ = self.control.send(Control::Pause);
    }

    /// 이어서 녹화한다.
    pub fn resume(&self) {
        let _ = self.control.send(Control::Resume);
    }

    /// 문제가 생겨 멈춘다. [`Recorder::stop`]의 결과에 `reason`이 담기며 그때까지를 저장한다.
    pub fn interrupt(&self, reason: String) {
        let _ = self.control.send(Control::Interrupt(reason));
    }

    /// 지금 상태.
    pub fn status(&self) -> Status {
        *lock(&self.status)
    }

    /// 문제가 생겨 스스로 끝났는지 여부. 그러면 [`Recorder::stop`]으로 결과를 받는다.
    pub fn is_finished(&self) -> bool {
        self.worker.is_finished()
    }

    /// 녹화를 끝내라고 알리고 바로 돌아온다. 저장하는 동안의 진행 정도는
    /// [`Recorder::status`]로, 끝났는지는 [`Recorder::is_finished`]로 확인한다.
    pub fn request_stop(&self) {
        let _ = self.control.send(Control::Stop);
    }

    /// 녹화를 끝내고 저장한다.
    pub fn stop(self) -> Result<Outcome, RecordError> {
        let _ = self.control.send(Control::Stop);
        self.worker.join().map_err(|_| RecordError::Stopped)?
    }
}

fn collect(
    mut source: Box<dyn FrameSource>,
    size: (u32, u32),
    latest: &Mutex<Latest>,
    done: &AtomicBool,
) {
    while !done.load(Ordering::SeqCst) {
        let error = match source.next_frame(SOURCE_WAIT) {
            Ok(Some(frame)) if (frame.width(), frame.height()) == size => {
                lock(latest).frame = Some(frame);
                continue;
            }
            Ok(Some(_)) => "화면 크기가 바뀌었습니다".to_owned(),
            Ok(None) => continue,
            Err(e) => e.to_string(),
        };
        lock(latest).error = Some(error);
        return;
    }
}

/// 인코딩 쪽이 다루는 화면.
struct Pictures<'a> {
    /// 지금 넣고 있는 화면. 화면이 바뀌지 않으면 계속 쓴다.
    current: Frame,
    latest: &'a Mutex<Latest>,
    decorator: Option<Decorator>,
}

impl Pictures<'_> {
    /// 새 화면이 있으면 바꾸고, 수집 오류를 돌려준다.
    fn update(&mut self) -> Option<String> {
        let mut latest = lock(self.latest);
        if let Some(frame) = latest.frame.take() {
            self.current = frame;
        }
        latest.error.clone()
    }

    /// 녹화 시간 `now`의 장면을 `count`번 넣는다.
    fn write(
        &mut self,
        encoder: &mut Encoder,
        count: u64,
        now: Duration,
    ) -> Result<(), RecordError> {
        if count == 0 {
            return Ok(());
        }
        let size = (self.current.width(), self.current.height());
        let drawn = self
            .decorator
            .as_mut()
            .map(|d| d.draw(self.current.data_mut(), size, now));
        let result = (0..count).try_for_each(|_| encoder.write(self.current.data()));
        if let Some(drawn) = drawn {
            drawn.restore(self.current.data_mut(), size.0);
        }
        result
    }
}

/// 끝내라는 요청이 오거나 문제가 생길 때까지 장면을 넣는다. 문제가 있었으면 이유를 돌려준다.
fn encode(
    mut encoder: Encoder,
    options: &Options,
    control: &Receiver<Control>,
    mut pictures: Pictures<'_>,
    mut track: Option<&mut Track>,
    status: &Mutex<Status>,
) -> Option<String> {
    let mut pacer = Pacer::new(options.fps, Instant::now());
    let mut count = Status::default();
    let mut stopping = false;
    let mut interrupted = None;
    let failure = loop {
        let error = pictures.update();
        let due = pacer.take(Instant::now());
        let now = pacer.elapsed(Instant::now());
        if let Err(e) = pictures.write(&mut encoder, due, now) {
            break Some(e.to_string());
        }
        count.frames += due;
        count.late += due.saturating_sub(1);
        count.elapsed = pacer.elapsed(Instant::now());
        count.paused = pacer.is_paused();
        *lock(status) = count;
        if let Some(track) = &mut track
            && let Err(e) = track.collect(&pacer)
        {
            break Some(format!("소리를 저장하지 못했습니다: {e}"));
        }
        if error.is_some() || stopping {
            break error.or(interrupted);
        }
        let wait = if pacer.is_paused() {
            PAUSED_WAIT
        } else {
            pacer.wait(Instant::now())
        };
        match control.recv_timeout(wait) {
            Ok(Control::Pause) => {
                // 멈추기 전까지의 소리를 먼저 쓴다. 실패하면 다음 번에 알게 된다.
                if let Some(track) = &mut track {
                    let _ = track.collect(&pacer);
                }
                pacer.pause(Instant::now());
            }
            Ok(Control::Resume) => {
                if pacer.is_paused()
                    && let Some(decorator) = &mut pictures.decorator
                {
                    decorator.skip();
                }
                pacer.resume(Instant::now());
            }
            // 끝내기 직전까지의 장면을 한 번 더 넣고 끝낸다.
            Ok(Control::Stop) | Err(RecvTimeoutError::Disconnected) => stopping = true,
            Ok(Control::Interrupt(reason)) => {
                interrupted = Some(reason);
                stopping = true;
            }
            Err(RecvTimeoutError::Timeout) => {}
        }
    };
    // 인코더가 실패했으면 그 이유가 더 자세하다.
    match encoder.finish() {
        Ok(()) => failure,
        Err(e) => Some(e.to_string()),
    }
}

fn finish(
    options: Options,
    track: Option<Track>,
    status: &Arc<Mutex<Status>>,
    interrupted: Option<String>,
) -> Result<Outcome, RecordError> {
    let last = *lock(status);
    let duration = Duration::from_secs_f64(last.frames as f64 / f64::from(options.fps.max(1)));
    lock(status).finishing = Some(0);
    // 소리의 끝을 정리하지 못해도 영상은 저장한다.
    let sound_lost = track.and_then(|t| {
        t.finish(duration)
            .unwrap_or_else(|e| Some(format!("소리를 저장하지 못했습니다: {e}")))
    });
    let shared = Arc::clone(status);
    let report = Box::new(move |at: Duration| {
        let done = at.as_secs_f64() / duration.as_secs_f64().max(0.001);
        lock(&shared).finishing = Some((done * 100.0).clamp(0.0, 99.0) as u8);
    });
    // 문제가 있었어도 임시 파일에 남은 만큼은 저장한다.
    if let Err(e) = remux(
        &options.ffmpeg,
        &options.temp,
        &options.output,
        Some(report),
    ) {
        return Err(match interrupted {
            Some(reason) => RecordError::Encoder(reason),
            None => e,
        });
    }
    Ok(Outcome {
        path: options.output,
        duration,
        status: last,
        interrupted,
        sound_lost,
    })
}
