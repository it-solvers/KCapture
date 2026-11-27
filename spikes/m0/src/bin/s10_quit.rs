//! 시험 10: 녹화 중 종료 요청(종료·로그아웃·시스템 종료)을 멈추고 물어본다.
//! 인자: <출력 폴더> <ffmpeg 경로> <ask|cancel|confirm|once>
//! `once`는 첫 요청은 취소, 두 번째 요청은 확인으로 답한다.
//! `cancel`, `confirm`, `once`는 대화 상자 없이 자동으로 답하는 자동 시험용이다.
use m0::Res;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{define_class, msg_send, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSApplication, NSApplicationActivationPolicy,
    NSApplicationDelegate, NSApplicationTerminateReply,
};
use objc2_foundation::{NSObject, NSObjectProtocol, NSProcessInfo, NSString};
use std::cell::RefCell;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

struct Recorder {
    stop: Arc<AtomicBool>,
    worker: JoinHandle<bool>,
}

struct State {
    log: PathBuf,
    answer: String,
    recorder: RefCell<Option<Recorder>>,
    asked: AtomicBool,
}

impl State {
    fn log(&self, text: &str) {
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&self.log) {
            // 기록 실패는 시험 동작에 영향을 주지 않는다.
            let _ = writeln!(f, "{time} {text}");
        }
    }

    /// 녹화를 멈추고 파일을 마무리한다.
    fn finish(&self) {
        if let Some(r) = self.recorder.borrow_mut().take() {
            r.stop.store(true, Ordering::SeqCst);
            let ok = r.worker.join().unwrap_or(false);
            self.log(&format!("녹화 저장 완료: {ok}"));
        }
    }
}

define_class!(
    // SAFETY: NSObject에는 하위 클래스 제약이 없고 Drop을 구현하지 않는다.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = State]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl NSApplicationDelegate for Delegate {
        #[unsafe(method(applicationShouldTerminate:))]
        fn should_terminate(&self, app: &NSApplication) -> NSApplicationTerminateReply {
            let state = self.ivars();
            state.log("종료 요청 받음");
            let confirmed = match state.answer.as_str() {
                "cancel" => false,
                "confirm" => true,
                "once" => state.asked.swap(true, Ordering::SeqCst),
                _ => {
                    let mtm = self.mtm();
                    app.activate();
                    let alert = NSAlert::new(mtm);
                    alert
                        .setMessageText(&NSString::from_str("녹화가 중단됩니다. 컴퓨터를 끌까요?"));
                    alert.addButtonWithTitle(&NSString::from_str("끄기"));
                    alert.addButtonWithTitle(&NSString::from_str("취소"));
                    alert.runModal() == NSAlertFirstButtonReturn
                }
            };
            if confirmed {
                state.log("확인: 저장 후 종료");
                state.finish();
                NSApplicationTerminateReply::TerminateNow
            } else {
                state.log("취소: 녹화 계속");
                NSApplicationTerminateReply::TerminateCancel
            }
        }
    }
);

/// 화면 대신 회색 프레임을 30fps로 FFmpeg에 넘기는 가짜 녹화.
fn start_recording(ffmpeg: &str, path: PathBuf) -> Res<Recorder> {
    let mut child = Command::new(ffmpeg)
        .args(["-y", "-loglevel", "error", "-f", "rawvideo"])
        .args(["-pix_fmt", "bgra", "-s", "320x180", "-r", "30"])
        .args(["-i", "pipe:0", "-c:v", "libx264", "-pix_fmt", "yuv420p"])
        .arg(path)
        .stdin(Stdio::piped())
        .spawn()?;
    let mut stdin = child.stdin.take().ok_or("stdin 없음")?;
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    let worker = std::thread::spawn(move || {
        let mut n: u32 = 0;
        while !flag.load(Ordering::SeqCst) {
            if stdin
                .write_all(&vec![(n % 256) as u8; 320 * 180 * 4])
                .is_err()
            {
                break;
            }
            n += 1;
            std::thread::sleep(Duration::from_millis(33));
        }
        drop(stdin);
        child.wait().is_ok_and(|s| s.success())
    });
    Ok(Recorder { stop, worker })
}

fn main() -> Res<()> {
    let mut args = std::env::args().skip(1);
    let dir = PathBuf::from(args.next().ok_or("출력 폴더 필요")?);
    let ffmpeg = args.next().ok_or("ffmpeg 경로 필요")?;
    let answer = args.next().unwrap_or_else(|| "ask".into());

    let mtm = MainThreadMarker::new().ok_or("주 스레드가 아님")?;
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    // 시스템이 묻지 않고 바로 끝내지 못하게 한다.
    NSProcessInfo::processInfo().disableSuddenTermination();

    let recorder = start_recording(&ffmpeg, dir.join(format!("s10_{answer}.mp4")))?;
    let state = State {
        log: dir.join(format!("s10_{answer}.log")),
        answer,
        recorder: RefCell::new(Some(recorder)),
        asked: AtomicBool::new(false),
    };
    state.log("시작: 녹화 중");
    let this = Delegate::alloc(mtm).set_ivars(state);
    // SAFETY: NSObject의 init을 그대로 호출한다.
    let delegate: Retained<Delegate> = unsafe { msg_send![super(this), init] };
    app.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    app.run();
    Ok(())
}
