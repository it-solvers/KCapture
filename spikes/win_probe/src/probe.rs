//! 윈도우에서만 도는 시험 항목들.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use global_hotkey::GlobalHotKeyManager;
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{CreateSolidBrush, InvalidateRect};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::{
    ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, SetThreadExecutionState,
};
use windows::Win32::System::Shutdown::{ShutdownBlockReasonCreate, ShutdownBlockReasonDestroy};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, INPUT, INPUT_0, INPUT_MOUSE, MOUSE_EVENT_FLAGS, MOUSEEVENTF_LEFTDOWN,
    MOUSEEVENTF_LEFTUP, MOUSEEVENTF_WHEEL, MOUSEINPUT, SendInput, VK_LBUTTON,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetCursorPos, HWND_TOPMOST, MSG, PM_REMOVE,
    PeekMessageW, RegisterClassW, SW_SHOW, SWP_NOMOVE, SWP_NOSIZE, SetCursorPos,
    SetForegroundWindow, SetWindowDisplayAffinity, SetWindowPos, ShowWindow, TranslateMessage,
    WDA_EXCLUDEFROMCAPTURE, WDA_NONE, WM_MOUSEWHEEL, WNDCLASSW, WS_EX_TOPMOST, WS_POPUP,
    WS_VISIBLE,
};
use windows::core::{PCWSTR, w};
use windows_capture::capture::{Context, GraphicsCaptureApiHandler};
use windows_capture::frame::Frame;
use windows_capture::graphics_capture_api::InternalCaptureControl;
use windows_capture::monitor::Monitor;
use windows_capture::settings::{
    ColorFormat, CursorCaptureSettings, DirtyRegionSettings, DrawBorderSettings,
    MinimumUpdateIntervalSettings, SecondaryWindowSettings, Settings,
};

use crate::tone;

type Res<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

/// 시험 창의 위치와 크기(화면 픽셀).
const WINDOW: (i32, i32, i32, i32) = (100, 100, 600, 400);
static WHEEL: AtomicI32 = AtomicI32::new(0);
/// 시험 창의 색을 바꾸는 간격(밀리초).
static ANIMATE_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(33);

struct Report {
    folder: PathBuf,
    file: &'static str,
    lines: Vec<String>,
}

impl Report {
    fn add(&mut self, name: &str, result: Res<(bool, String)>) {
        let line = match result {
            Ok((true, note)) => format!("[성공] {name}: {note}"),
            Ok((false, note)) => format!("[실패] {name}: {note}"),
            Err(e) => format!("[오류] {name}: {e}"),
        };
        println!("{line}");
        self.lines.push(line);
        // 도중에 멈춰도 그때까지의 결과가 남게 항목마다 다시 쓴다.
        let text = format!("\u{feff}{}\r\n", self.lines.join("\r\n"));
        if let Err(e) = std::fs::write(self.folder.join(self.file), text) {
            eprintln!("결과를 쓰지 못했습니다: {e}");
        }
    }

    /// 항목 하나를 시험한다. 패닉이 나도 다음 항목을 이어 간다.
    fn run(&mut self, name: &str, test: impl FnOnce(&Path) -> Res<(bool, String)>) {
        println!("... {name}");
        let folder = self.folder.clone();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| test(&folder)))
            .unwrap_or_else(|_| Err("시험 중 패닉".into()));
        self.add(name, result);
    }
}

/// 시험 항목을 모두 실행한다.
pub fn run() {
    // SAFETY: 프로그램 시작 때 한 번 배율 인식 방식을 정한다.
    let dpi = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let folder = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_default()
        .join("w0-results");
    if let Err(e) = std::fs::create_dir_all(&folder) {
        eprintln!("결과 폴더를 만들지 못했습니다: {e}");
        wait_enter();
        return;
    }
    println!("K캡처 윈도우 기술 검증(W0). 약 1분 걸립니다. 끝날 때까지 마우스를 만지지 마세요.");
    println!("시험음이 5초쯤 들립니다.\n");
    let mut report = Report {
        folder,
        file: "report.txt",
        lines: Vec::new(),
    };
    report.run("배율 인식 설정", |_| {
        Ok((dpi.is_ok(), format!("{dpi:?}")))
    });
    report.run("운영체제", |_| command("cmd", &["/c", "ver"]));
    report.run("프로세서", |_| {
        Ok((
            true,
            format!(
                "{} (프로그램 {})",
                std::env::var("PROCESSOR_IDENTIFIER").unwrap_or_default(),
                std::env::consts::ARCH
            ),
        ))
    });
    report.run("WebView2(화면을 그리는 부품)", |_| webview2());
    report.run("모니터 목록", |_| monitors());
    report.run("스크린샷(xcap)", screenshot);
    let window = TestWindow::open();
    report.run("영상 5초(Graphics Capture)", |f| video(f, &window));
    report.run("내 창을 캡처에서 빼기", |f| exclusion(f, &window));
    report.run("영상에서 커서 빼기·넣기", cursor);
    report.run("마우스 휠 입력 보내기", |_| wheel(&window));
    report.run("클릭 감지", |_| click());
    report.run("종료 멈추기 등록", |_| shutdown_block(&window));
    drop(window);
    report.run("전역 단축키 등록", |_| hotkeys());
    report.run("잠자기 막기", |_| keep_awake());
    report.run("컴퓨터 소리 녹음(루프백)", loopback);
    report.run("마이크 3초", microphone);
    send(&report.folder);
    wait_enter();
}

/// `seconds`초 뒤에 화면의 (`x`, `y`)에 있는 창을 알리고, 윈도우 안에서 그 점을 왼쪽 클릭한다.
pub fn who(x: i32, y: i32, seconds: u64) {
    use windows::Win32::UI::WindowsAndMessaging::{
        GA_ROOT, GWL_EXSTYLE, GetAncestor, GetClassNameW, GetWindowLongPtrW, GetWindowRect,
        GetWindowTextW, WindowFromPoint,
    };
    // SAFETY: 프로그램 시작 때 한 번 배율 인식 방식을 정한다.
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    thread::sleep(Duration::from_secs(seconds));
    // SAFETY: 점 아래 창의 정보를 읽기만 한다.
    unsafe {
        let hit = WindowFromPoint(POINT { x, y });
        for (label, window) in [("창", hit), ("맨 위 창", GetAncestor(hit, GA_ROOT))] {
            let (mut title, mut class) = ([0u16; 128], [0u16; 128]);
            let t = GetWindowTextW(window, &mut title) as usize;
            let c = GetClassNameW(window, &mut class) as usize;
            let mut area = windows::Win32::Foundation::RECT::default();
            let _ = GetWindowRect(window, &mut area);
            println!(
                "{label}: [{}] {} 위치 ({},{})-({},{}) 확장 속성 {:#x}",
                String::from_utf16_lossy(&title[..t]),
                String::from_utf16_lossy(&class[..c]),
                area.left,
                area.top,
                area.right,
                area.bottom,
                GetWindowLongPtrW(window, GWL_EXSTYLE),
            );
        }
        let _ = SetCursorPos(x, y);
    }
    thread::sleep(Duration::from_millis(500));
    mouse(MOUSEEVENTF_LEFTDOWN, 0);
    thread::sleep(Duration::from_millis(80));
    mouse(MOUSEEVENTF_LEFTUP, 0);
    println!("({x},{y})를 클릭했습니다");
}

/// `seconds`초 뒤에 6초 동안 997Hz 시험음을 내며 마우스를 (200,200)~(600,450)에서 움직이고 두 번
/// 누른다. 녹화 시험에 쓴다.
pub fn act(seconds: u64) {
    // SAFETY: 프로그램 시작 때 한 번 배율 인식 방식을 정한다.
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    thread::sleep(Duration::from_secs(seconds));
    let player = tone_player(997.0);
    if let Err(e) = &player {
        println!("시험음을 내지 못했습니다: {e}");
    }
    for step in 0..120 {
        let t = f64::from(step) / 120.0;
        // SAFETY: 화면 안의 좌표로 커서를 옮긴다.
        unsafe {
            let _ = SetCursorPos(200 + (400.0 * t) as i32, 200 + (250.0 * t) as i32);
        }
        if step == 40 || step == 80 {
            mouse(MOUSEEVENTF_LEFTDOWN, 0);
            thread::sleep(Duration::from_millis(80));
            mouse(MOUSEEVENTF_LEFTUP, 0);
        }
        thread::sleep(Duration::from_millis(50));
    }
    drop(player);
}

/// 기본 출력 장치로 `frequency` 시험음을 낸다. 돌려받은 값을 버리면 멈춘다.
fn tone_player(frequency: f64) -> Res<cpal::Stream> {
    let host = cpal::default_host();
    let device = host.default_output_device().ok_or("출력 장치 없음")?;
    let config = device.default_output_config()?;
    let rate = f64::from(config.sample_rate().0);
    let channels = usize::from(config.channels()).max(1);
    let mut phase = 0u64;
    let player = device.build_output_stream(
        &config.into(),
        move |out: &mut [f32], _: &_| {
            for frame in out.chunks_mut(channels) {
                let angle = std::f64::consts::TAU * frequency * phase as f64 / rate;
                frame.fill(angle.sin() as f32 * 0.15);
                phase += 1;
            }
        },
        |e| eprintln!("소리 오류: {e}"),
        None,
    )?;
    player.play()?;
    Ok(player)
}

/// FFmpeg 영상 저장 시험만 실행한다. `ffmpeg.exe`와 `ffprobe.exe`가 실행 파일 옆에 있어야 한다.
pub fn run_video() {
    // SAFETY: 프로그램 시작 때 한 번 배율 인식 방식을 정한다.
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let tools = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_default();
    let folder = tools.join("w0-video");
    if let Err(e) = std::fs::create_dir_all(&folder) {
        eprintln!("결과 폴더를 만들지 못했습니다: {e}");
        wait_enter();
        return;
    }
    println!("K캡처 윈도우 영상 저장 시험. 약 30초 걸립니다.\n");
    let mut report = Report {
        folder,
        file: "report-video.txt",
        lines: Vec::new(),
    };
    let window = TestWindow::open();
    if let Some(w) = &window {
        w.animate.store(true, Ordering::SeqCst);
    }
    report.run("화면 10초를 MP4로 저장", |f| {
        crate::video::record(&tools, f)
    });
    drop(window);
    report.run("압축 속도", |f| crate::video::speed(&tools, f));
    send(&report.folder);
    wait_enter();
}

fn send(folder: &Path) {
    println!("\n끝났습니다. 결과: {}", folder.display());
    if let Some(address) = option_env!("PROBE_UPLOAD") {
        match upload(folder, address) {
            Ok(count) => println!("결과 {count}개를 맥({address})에 보냈습니다."),
            Err(e) => println!("결과를 보내지 못했습니다: {e}"),
        }
    }
}

/// 결과 파일을 같은 컴퓨터의 가상 네트워크에 있는 맥(`serve.py`)으로 보낸다. 주소는 빌드할 때
/// `PROBE_UPLOAD`로 준 값뿐이며, 없으면 아무것도 보내지 않는다.
fn upload(folder: &Path, address: &str) -> Res<usize> {
    use std::io::{Read, Write};
    let mut count = 0;
    for entry in std::fs::read_dir(folder)? {
        let path = entry?.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let data = std::fs::read(&path)?;
        let mut stream = std::net::TcpStream::connect(address)?;
        stream.set_read_timeout(Some(Duration::from_secs(20)))?;
        write!(
            stream,
            "PUT /result/{name} HTTP/1.1\r\nHost: {address}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            data.len()
        )?;
        stream.write_all(&data)?;
        let mut answer = String::new();
        stream.read_to_string(&mut answer)?;
        if !answer.starts_with("HTTP/1.0 200") && !answer.starts_with("HTTP/1.1 200") {
            return Err(format!("{name}: {}", answer.lines().next().unwrap_or_default()).into());
        }
        count += 1;
    }
    Ok(count)
}

fn wait_enter() {
    println!("Enter 키를 누르면 닫힙니다.");
    let mut line = String::new();
    // 입력을 읽지 못하면 바로 닫는다.
    let _ = std::io::stdin().read_line(&mut line);
}

fn command(program: &str, args: &[&str]) -> Res<(bool, String)> {
    let out = std::process::Command::new(program).args(args).output()?;
    let text: String = String::from_utf8_lossy(&out.stdout)
        .chars()
        .filter(|c| c.is_ascii())
        .collect();
    Ok((
        out.status.success(),
        text.split_whitespace().collect::<Vec<_>>().join(" "),
    ))
}

fn webview2() -> Res<(bool, String)> {
    let id = "{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}";
    for key in [
        format!(r"HKLM\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{id}"),
        format!(r"HKLM\SOFTWARE\Microsoft\EdgeUpdate\Clients\{id}"),
        format!(r"HKCU\Software\Microsoft\EdgeUpdate\Clients\{id}"),
    ] {
        if let Ok((true, text)) = command("reg", &["query", &key, "/v", "pv"]) {
            return Ok((true, text));
        }
    }
    Ok((false, "설치 정보를 찾지 못함".into()))
}

fn monitors() -> Res<(bool, String)> {
    let list = xcap::Monitor::all()?;
    let mut notes = Vec::new();
    for m in &list {
        notes.push(format!(
            "{}x{} 배율 {} 위치 ({},{}){}",
            m.width()?,
            m.height()?,
            m.scale_factor()?,
            m.x()?,
            m.y()?,
            if m.is_primary()? { " 주" } else { "" }
        ));
    }
    Ok((!list.is_empty(), notes.join(" / ")))
}

fn primary() -> Res<xcap::Monitor> {
    xcap::Monitor::all()?
        .into_iter()
        .find(|m| m.is_primary().unwrap_or(false))
        .ok_or_else(|| "주 모니터 없음".into())
}

fn screenshot(folder: &Path) -> Res<(bool, String)> {
    let monitor = primary()?;
    let start = Instant::now();
    let image = monitor.capture_image()?;
    let ms = start.elapsed().as_millis();
    image.save(folder.join("shot.png"))?;
    let same = (image.width(), image.height()) == (monitor.width()?, monitor.height()?);
    Ok((
        same,
        format!(
            "{}x{}, {ms}ms, 모니터 크기와 {}",
            image.width(),
            image.height(),
            if same { "같음" } else { "다름" }
        ),
    ))
}

// ---------- 시험 창 ----------

/// 자홍색 창. 별도 스레드가 창의 메시지를 처리하고, 켜 두면 색을 계속 바꾼다.
struct TestWindow {
    handle: isize,
    animate: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message == WM_MOUSEWHEEL {
        WHEEL.fetch_add(i32::from((wparam.0 >> 16) as u16 as i16), Ordering::SeqCst);
    }
    // SAFETY: 받은 값을 그대로 기본 처리에 넘긴다.
    unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
}

fn create_window(class: PCWSTR, color: u32) -> Res<HWND> {
    // SAFETY: 창 종류를 등록하고 같은 스레드에서 창을 만든다.
    unsafe {
        let instance = GetModuleHandleW(None)?;
        let wc = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance.into(),
            lpszClassName: class,
            hbrBackground: CreateSolidBrush(COLORREF(color)),
            ..Default::default()
        };
        RegisterClassW(&wc);
        let (x, y, width, height) = WINDOW;
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST,
            class,
            w!("K캡처 시험 창"),
            WS_POPUP | WS_VISIBLE,
            x,
            y,
            width,
            height,
            None,
            None,
            Some(instance.into()),
            None,
        )?;
        let _ = ShowWindow(hwnd, SW_SHOW);
        SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE,
        )?;
        let _ = SetForegroundWindow(hwnd);
        Ok(hwnd)
    }
}

fn pump() {
    let mut message = MSG::default();
    // SAFETY: 이 스레드의 메시지를 꺼내 처리한다.
    unsafe {
        while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}

impl TestWindow {
    fn open() -> Option<Self> {
        let (sender, receiver) = mpsc::channel();
        let animate = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));
        let (moving, done) = (Arc::clone(&animate), Arc::clone(&stop));
        thread::spawn(move || {
            let Ok(hwnd) = create_window(w!("KCaptureProbe"), 0x00FF_00FF) else {
                return;
            };
            if sender.send(hwnd.0 as isize).is_err() {
                return;
            }
            let mut step = 0u32;
            while !done.load(Ordering::SeqCst) {
                pump();
                if moving.load(Ordering::SeqCst) {
                    step += 1;
                    // SAFETY: 같은 스레드가 만든 창을 다시 그린다.
                    unsafe {
                        let dc = windows::Win32::Graphics::Gdi::GetDC(Some(hwnd));
                        let brush = CreateSolidBrush(COLORREF((step * 37 % 256) | 0x00FF_0000));
                        let area = windows::Win32::Foundation::RECT {
                            left: 0,
                            top: 0,
                            right: WINDOW.2,
                            bottom: WINDOW.3,
                        };
                        windows::Win32::Graphics::Gdi::FillRect(dc, &area, brush);
                        let _ = windows::Win32::Graphics::Gdi::DeleteObject(brush.into());
                        windows::Win32::Graphics::Gdi::ReleaseDC(Some(hwnd), dc);
                    }
                }
                thread::sleep(Duration::from_millis(ANIMATE_MS.load(Ordering::SeqCst)));
            }
        });
        let handle = receiver.recv_timeout(Duration::from_secs(5)).ok()?;
        thread::sleep(Duration::from_millis(800));
        Some(Self {
            handle,
            animate,
            stop,
        })
    }

    fn hwnd(&self) -> HWND {
        HWND(self.handle as *mut _)
    }
}

impl Drop for TestWindow {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        thread::sleep(Duration::from_millis(200));
    }
}

fn need(window: &Option<TestWindow>) -> Res<&TestWindow> {
    window
        .as_ref()
        .ok_or_else(|| "시험 창을 만들지 못함".into())
}

// ---------- Graphics Capture ----------

#[derive(Default)]
struct Grabbed {
    frames: u32,
    arrived: Vec<Instant>,
    first: Option<(u32, u32, Vec<u8>)>,
}

struct Grabber {
    shared: Arc<Mutex<Grabbed>>,
    start: Instant,
    length: Duration,
}

impl GraphicsCaptureApiHandler for Grabber {
    type Flags = (Arc<Mutex<Grabbed>>, Duration);
    type Error = Box<dyn std::error::Error + Send + Sync>;

    fn new(context: Context<Self::Flags>) -> Result<Self, Self::Error> {
        Ok(Self {
            shared: context.flags.0,
            start: Instant::now(),
            length: context.flags.1,
        })
    }

    fn on_frame_arrived(
        &mut self,
        frame: &mut Frame,
        control: InternalCaptureControl,
    ) -> Result<(), Self::Error> {
        let (width, height) = (frame.width(), frame.height());
        let mut shared = self.shared.lock().map_err(|_| "잠금 실패")?;
        shared.frames += 1;
        shared.arrived.push(Instant::now());
        if shared.first.is_none() {
            let buffer = frame.buffer()?;
            let mut packed = Vec::new();
            let data = buffer.as_nopadding_buffer(&mut packed).to_vec();
            shared.first = Some((width, height, data));
        }
        if self.start.elapsed() >= self.length {
            control.stop();
        }
        Ok(())
    }
}

/// 화면이 1초에 약 60번 바뀌는 동안, 받는 최소 간격 설정마다 장면이 들어오는 간격을 잰다.
pub fn pace() {
    // SAFETY: 프로그램 시작 때 한 번 배율 인식 방식을 정한다.
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let folder = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_default()
        .join("w-pace");
    if let Err(e) = std::fs::create_dir_all(&folder) {
        eprintln!("결과 폴더를 만들지 못했습니다: {e}");
        return;
    }
    let mut report = Report {
        folder,
        file: "pace.txt",
        lines: Vec::new(),
    };
    ANIMATE_MS.store(16, Ordering::SeqCst);
    let window = TestWindow::open();
    if let Some(w) = &window {
        w.animate.store(true, Ordering::SeqCst);
    }
    for (name, setting) in [
        ("기본", None),
        ("33.3ms", Some(33_333)),
        ("25ms", Some(25_000)),
        ("16ms", Some(16_000)),
        ("33.3ms(다시)", Some(33_333)),
    ] {
        report.run(name, |_| {
            let interval = setting.map_or(MinimumUpdateIntervalSettings::Default, |micros| {
                MinimumUpdateIntervalSettings::Custom(Duration::from_micros(micros))
            });
            let grabbed = grab_at(
                Duration::from_secs(8),
                CursorCaptureSettings::Default,
                interval,
            )?;
            let gaps: Vec<f64> = grabbed
                .arrived
                .windows(2)
                .map(|w| w[1].duration_since(w[0]).as_secs_f64() * 1000.0)
                .collect();
            let count =
                |low: f64, high: f64| gaps.iter().filter(|&&g| g >= low && g < high).count();
            let total: f64 = gaps.iter().sum();
            // 녹화기처럼 1/30초마다 가장 새 장면을 뽑을 때, 새 장면이 없어 앞 장면이 반복되는 비율.
            // 뽑는 시작 시점에 따라 달라 열 가지 시작 시점의 평균을 낸다.
            let (mut repeated, mut taken) = (0u32, 0u32);
            if let Some(&first) = grabbed.arrived.first() {
                let times: Vec<f64> = grabbed
                    .arrived
                    .iter()
                    .map(|t| t.duration_since(first).as_secs_f64() * 1000.0)
                    .collect();
                for phase in 0..10 {
                    let mut at = f64::from(phase) * 10.0 / 3.0 + 40.0;
                    let mut seen = times.partition_point(|&t| t <= at);
                    while at + 100.0 / 3.0 < total {
                        at += 100.0 / 3.0;
                        let now = times.partition_point(|&t| t <= at);
                        repeated += u32::from(now == seen);
                        taken += 1;
                        seen = now;
                    }
                }
            }
            Ok((
                true,
                format!(
                    "반복 {:.1}%, 초당 {:.1}장, 간격 ms [<25: {}] [25~42: {}] [42~59: {}] [59~: {}], 최대 {:.0}",
                    100.0 * f64::from(repeated) / f64::from(taken.max(1)),
                    gaps.len() as f64 / (total / 1000.0),
                    count(0.0, 25.0),
                    count(25.0, 42.0),
                    count(42.0, 59.0),
                    count(59.0, f64::MAX),
                    gaps.iter().fold(0.0_f64, |a, &b| a.max(b)),
                ),
            ))
        });
    }
    drop(window);
    send(&report.folder);
}

/// `seconds`초 동안 1초에 약 60번 색이 바뀌는 창을 (100,100)에 600×400으로 보여 준다.
pub fn show(seconds: u64) {
    // SAFETY: 프로그램 시작 때 한 번 배율 인식 방식을 정한다.
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    ANIMATE_MS.store(16, Ordering::SeqCst);
    let window = TestWindow::open();
    if let Some(w) = &window {
        w.animate.store(true, Ordering::SeqCst);
    }
    thread::sleep(Duration::from_secs(seconds));
}

/// `length` 동안 주 모니터를 받는다. 화면이 바뀌지 않으면 장면이 오지 않을 수 있어 시간도 따로 잰다.
fn grab(length: Duration, cursor: CursorCaptureSettings) -> Res<Grabbed> {
    grab_at(length, cursor, MinimumUpdateIntervalSettings::Default)
}

fn grab_at(
    length: Duration,
    cursor: CursorCaptureSettings,
    interval: MinimumUpdateIntervalSettings,
) -> Res<Grabbed> {
    let shared = Arc::new(Mutex::new(Grabbed::default()));
    let settings = Settings::new(
        Monitor::primary()?,
        cursor,
        DrawBorderSettings::Default,
        SecondaryWindowSettings::Default,
        interval,
        DirtyRegionSettings::Default,
        ColorFormat::Rgba8,
        (Arc::clone(&shared), length),
    );
    let control = Grabber::start_free_threaded(settings)?;
    let end = Instant::now() + length + Duration::from_secs(2);
    while !control.is_finished() && Instant::now() < end {
        thread::sleep(Duration::from_millis(50));
    }
    control.stop()?;
    let mut lock = shared.lock().map_err(|_| "잠금 실패")?;
    Ok(std::mem::take(&mut *lock))
}

fn save_rgba(path: &Path, image: &(u32, u32, Vec<u8>)) -> Res<()> {
    let picture = xcap::image::RgbaImage::from_raw(image.0, image.1, image.2.clone())
        .ok_or("그림 크기가 맞지 않음")?;
    picture.save(path)?;
    Ok(())
}

fn video(folder: &Path, window: &Option<TestWindow>) -> Res<(bool, String)> {
    let window = need(window)?;
    window.animate.store(true, Ordering::SeqCst);
    let start = Instant::now();
    let grabbed = grab(Duration::from_secs(5), CursorCaptureSettings::Default);
    window.animate.store(false, Ordering::SeqCst);
    // SAFETY: 살아 있는 시험 창을 다시 칠하게 한다.
    unsafe {
        let _ = InvalidateRect(Some(window.hwnd()), None, true);
    }
    thread::sleep(Duration::from_millis(500));
    let grabbed = grabbed?;
    let seconds = start.elapsed().as_secs_f64();
    let first = grabbed.first.as_ref().ok_or("장면이 오지 않음")?;
    save_rgba(&folder.join("video-first.png"), first)?;
    Ok((
        grabbed.frames >= 60,
        format!(
            "{}x{}, {}장 / {seconds:.1}초",
            first.0, first.1, grabbed.frames
        ),
    ))
}

/// 시험 창 안쪽에서 자홍색 픽셀의 비율. `rgba`는 화면 전체다.
fn magenta(width: u32, rgba: &[u8]) -> f64 {
    let (x, y, w, h) = WINDOW;
    let (mut hit, mut all) = (0u32, 0u32);
    for row in (y + 4)..(y + h - 4) {
        for column in (x + 4)..(x + w - 4) {
            let at = (row as usize * width as usize + column as usize) * 4;
            if let Some(p) = rgba.get(at..at + 3) {
                all += 1;
                hit += u32::from(p[0] > 240 && p[1] < 15 && p[2] > 240);
            }
        }
    }
    f64::from(hit) / f64::from(all.max(1))
}

fn exclusion(folder: &Path, window: &Option<TestWindow>) -> Res<(bool, String)> {
    let window = need(window)?;
    let mut notes = Vec::new();
    let mut shares = Vec::new();
    for (label, affinity) in [("보통", WDA_NONE), ("제외", WDA_EXCLUDEFROMCAPTURE)] {
        // SAFETY: 이 프로그램이 만든 창의 표시 속성을 바꾼다.
        let set = unsafe { SetWindowDisplayAffinity(window.hwnd(), affinity) };
        // SAFETY: 살아 있는 시험 창을 다시 칠하게 한다.
        unsafe {
            let _ = InvalidateRect(Some(window.hwnd()), None, true);
        }
        thread::sleep(Duration::from_millis(700));
        let shot = primary()?.capture_image()?;
        let a = magenta(shot.width(), shot.as_raw());
        shot.save(folder.join(format!("exclude-xcap-{label}.png")))?;
        window.animate.store(false, Ordering::SeqCst);
        let grabbed = grab(Duration::from_millis(1500), CursorCaptureSettings::Default)?;
        let b = match &grabbed.first {
            Some(f) => {
                save_rgba(&folder.join(format!("exclude-wgc-{label}.png")), f)?;
                magenta(f.0, &f.2)
            }
            None => -1.0,
        };
        notes.push(format!(
            "{label}(설정 {}): xcap {:.0}%, Graphics Capture {:.0}%",
            if set.is_ok() { "됨" } else { "안 됨" },
            a * 100.0,
            b * 100.0
        ));
        shares.push((a, b));
    }
    // SAFETY: 이 프로그램이 만든 창의 표시 속성을 되돌린다.
    unsafe {
        let _ = SetWindowDisplayAffinity(window.hwnd(), WDA_NONE);
    }
    let ok = shares[0].0 > 0.9 && shares[1].0 < 0.05 && (0.0..0.05).contains(&shares[1].1);
    Ok((ok, format!("창이 보이는 비율 — {}", notes.join("; "))))
}

fn cursor(folder: &Path) -> Res<(bool, String)> {
    let (x, y) = (WINDOW.0 + 200, WINDOW.1 + 150);
    // SAFETY: 커서를 시험 창 안으로 옮긴다.
    unsafe { SetCursorPos(x, y)? };
    thread::sleep(Duration::from_millis(500));
    let mut grabbed = Vec::new();
    for (label, setting) in [
        ("with", CursorCaptureSettings::WithCursor),
        ("without", CursorCaptureSettings::WithoutCursor),
    ] {
        let mover = thread::spawn(move || {
            for i in 0..20 {
                // SAFETY: 장면이 오도록 커서를 조금씩 움직인다.
                unsafe {
                    let _ = SetCursorPos(x + i % 2, y);
                }
                thread::sleep(Duration::from_millis(50));
            }
            // SAFETY: 비교할 수 있게 같은 자리에 둔다.
            unsafe {
                let _ = SetCursorPos(x, y);
            }
        });
        let result = grab(Duration::from_millis(800), setting);
        let _ = mover.join();
        let first = result?.first.ok_or("장면이 오지 않음")?;
        save_rgba(&folder.join(format!("cursor-{label}.png")), &first)?;
        grabbed.push(first);
    }
    let (a, b) = (&grabbed[0], &grabbed[1]);
    let mut different = 0;
    for row in y - 5..y + 40 {
        for column in x - 5..x + 40 {
            let at = (row as usize * a.0 as usize + column as usize) * 4;
            if a.2.get(at..at + 3) != b.2.get(at..at + 3) {
                different += 1;
            }
        }
    }
    Ok((
        different > 30,
        format!("커서 자리에서 두 그림이 다른 픽셀 {different}개"),
    ))
}

fn mouse(flags: MOUSE_EVENT_FLAGS, data: i32) -> u32 {
    let input = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                mouseData: data as u32,
                dwFlags: flags,
                ..Default::default()
            },
        },
    };
    // SAFETY: 값이 채워진 입력 하나를 보낸다.
    unsafe { SendInput(&[input], size_of::<INPUT>() as i32) }
}

fn wheel(window: &Option<TestWindow>) -> Res<(bool, String)> {
    let window = need(window)?;
    // SAFETY: 커서를 시험 창 위로 옮기고 창을 앞으로 가져온다.
    unsafe {
        SetCursorPos(WINDOW.0 + 300, WINDOW.1 + 200)?;
        let _ = SetForegroundWindow(window.hwnd());
    }
    thread::sleep(Duration::from_millis(500));
    WHEEL.store(0, Ordering::SeqCst);
    for _ in 0..5 {
        mouse(MOUSEEVENTF_WHEEL, -120);
        thread::sleep(Duration::from_millis(100));
    }
    thread::sleep(Duration::from_millis(500));
    let got = WHEEL.load(Ordering::SeqCst);
    Ok((got == -600, format!("보낸 값 -600, 창이 받은 값 {got}")))
}

fn click() -> Res<(bool, String)> {
    let mut seen = 0;
    for _ in 0..3 {
        mouse(MOUSEEVENTF_LEFTDOWN, 0);
        thread::sleep(Duration::from_millis(60));
        // SAFETY: 값만 읽는다.
        let down = unsafe { GetAsyncKeyState(i32::from(VK_LBUTTON.0)) } < 0;
        mouse(MOUSEEVENTF_LEFTUP, 0);
        thread::sleep(Duration::from_millis(150));
        seen += i32::from(down);
    }
    let mut at = POINT::default();
    // SAFETY: 커서 위치를 받아 온다.
    unsafe { GetCursorPos(&mut at)? };
    Ok((
        seen == 3,
        format!("눌림 확인 {seen}/3, 커서 위치 ({},{})", at.x, at.y),
    ))
}

fn shutdown_block(window: &Option<TestWindow>) -> Res<(bool, String)> {
    let window = need(window)?;
    // 다른 스레드가 만든 창에는 등록할 수 없어, 시험용 창을 이 스레드에서 만든다.
    let hwnd = create_window(w!("KCaptureProbeShutdown"), 0)?;
    // SAFETY: 이 스레드가 만든 창에 이유를 등록하고 지운다.
    let made = unsafe { ShutdownBlockReasonCreate(hwnd, w!("녹화 중입니다")) };
    // SAFETY: 위에서 등록한 것을 지우고 창을 없앤다.
    unsafe {
        let _ = ShutdownBlockReasonDestroy(hwnd);
        let _ = windows::Win32::UI::WindowsAndMessaging::DestroyWindow(hwnd);
    }
    pump();
    let _ = window;
    Ok((
        made.is_ok(),
        "등록만 시험함. 실제 종료 때의 동작은 따로 확인".into(),
    ))
}

fn hotkeys() -> Res<(bool, String)> {
    let manager = GlobalHotKeyManager::new()?;
    let codes = [
        Code::Digit1,
        Code::Digit2,
        Code::Digit3,
        Code::Digit4,
        Code::Digit5,
        Code::Digit6,
        Code::KeyL,
    ];
    let mut failed = Vec::new();
    for code in codes {
        let key = HotKey::new(Some(Modifiers::ALT | Modifiers::SHIFT), code);
        match manager.register(key) {
            Ok(()) => manager.unregister(key)?,
            Err(e) => failed.push(format!("{code:?}: {e}")),
        }
    }
    Ok((
        failed.is_empty(),
        if failed.is_empty() {
            "Alt+Shift+1~6, L 모두 등록됨".into()
        } else {
            failed.join(", ")
        },
    ))
}

fn keep_awake() -> Res<(bool, String)> {
    // SAFETY: 이 스레드의 전원 요청을 설정하고 되돌린다.
    let before = unsafe {
        SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED)
    };
    // SAFETY: 위와 같다.
    unsafe { SetThreadExecutionState(ES_CONTINUOUS) };
    Ok((before.0 != 0, "요청이 받아들여짐".into()))
}

// ---------- 소리 ----------

/// 장치에서 `seconds`초 동안 받은 첫 채널의 소리.
fn record(
    device: &cpal::Device,
    config: &cpal::SupportedStreamConfig,
    seconds: u64,
) -> Res<Vec<f32>> {
    let samples = Arc::new(Mutex::new(Vec::new()));
    let channels = usize::from(config.channels()).max(1);
    let shared = Arc::clone(&samples);
    let fail = |e| eprintln!("소리 오류: {e}");
    let stream_config: cpal::StreamConfig = config.clone().into();
    let stream = match config.sample_format() {
        cpal::SampleFormat::F32 => device.build_input_stream(
            &stream_config,
            move |data: &[f32], _: &_| {
                if let Ok(mut s) = shared.lock() {
                    s.extend(data.iter().step_by(channels));
                }
            },
            fail,
            None,
        )?,
        cpal::SampleFormat::I16 => device.build_input_stream(
            &stream_config,
            move |data: &[i16], _: &_| {
                if let Ok(mut s) = shared.lock() {
                    s.extend(
                        data.iter()
                            .step_by(channels)
                            .map(|&v| f32::from(v) / 32768.0),
                    );
                }
            },
            fail,
            None,
        )?,
        other => return Err(format!("다루지 않는 소리 형식: {other:?}").into()),
    };
    stream.play()?;
    thread::sleep(Duration::from_secs(seconds));
    drop(stream);
    let result = samples.lock().map_err(|_| "잠금 실패")?.clone();
    Ok(result)
}

fn loopback(folder: &Path) -> Res<(bool, String)> {
    const TONE: f64 = 997.0;
    let host = cpal::default_host();
    let device = host.default_output_device().ok_or("출력 장치 없음")?;
    let config = device.default_output_config()?;
    if config.sample_format() != cpal::SampleFormat::F32 {
        return Err(format!(
            "출력 형식이 {:?}라 시험음을 낼 수 없음",
            config.sample_format()
        )
        .into());
    }
    let rate = config.sample_rate().0;
    let channels = usize::from(config.channels()).max(1);
    let mut phase = 0u64;
    let player = device.build_output_stream(
        &config.clone().into(),
        move |out: &mut [f32], _: &_| {
            for frame in out.chunks_mut(channels) {
                let value = (std::f64::consts::TAU * TONE * phase as f64 / f64::from(rate)).sin()
                    as f32
                    * 0.15;
                frame.fill(value);
                phase += 1;
            }
        },
        |e| eprintln!("소리 오류: {e}"),
        None,
    )?;
    player.play()?;
    thread::sleep(Duration::from_millis(500));
    // 출력 장치에서 입력 흐름을 열면 윈도우의 루프백(나가는 소리를 되받기)이 된다.
    let samples = record(&device, &config, 5);
    drop(player);
    let samples = samples?;
    tone::save_wav(&folder.join("loopback.wav"), &samples, rate)?;
    let seconds = samples.len() as f64 / f64::from(rate);
    let share = tone::coverage(&samples, f64::from(rate), TONE);
    Ok((
        seconds > 4.5 && share > 0.8,
        format!(
            "{}, {rate}Hz {channels}채널, 길이 {seconds:.2}초, 시험음이 담긴 비율 {:.0}%, RMS {:.4}",
            device.name()?,
            share * 100.0,
            tone::rms(&samples)
        ),
    ))
}

fn microphone(folder: &Path) -> Res<(bool, String)> {
    let host = cpal::default_host();
    let device = host.default_input_device().ok_or("마이크 장치 없음")?;
    let config = device.default_input_config()?;
    let rate = config.sample_rate().0;
    let samples = record(&device, &config, 3)?;
    tone::save_wav(&folder.join("mic.wav"), &samples, rate)?;
    let seconds = samples.len() as f64 / f64::from(rate);
    Ok((
        seconds > 2.5,
        format!(
            "{}, {rate}Hz, 길이 {seconds:.2}초, RMS {:.5}",
            device.name()?,
            tone::rms(&samples)
        ),
    ))
}
