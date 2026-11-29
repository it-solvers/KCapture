//! W0 윈도우 기술 검증: 한 번 실행하면 항목을 차례로 시험하고 실행 파일 옆의
//! `w0-results` 폴더에 결과표(report.txt)와 그림, 소리를 남긴다. 빌드할 때 `PROBE_UPLOAD`를 주면
//! 그 주소(가상 컴퓨터를 돌리는 맥)로만 결과를 보낸다. 인터넷은 쓰지 않는다.
#![cfg_attr(not(windows), allow(dead_code, unused_imports))]

mod tone;

#[cfg(windows)]
mod probe;
#[cfg(windows)]
mod video;

#[cfg(windows)]
fn main() {
    // `ffmpeg`를 붙여 실행하면 영상 저장 시험만 한다.
    // `who x y 초`는 기다린 뒤 그 점의 창을 알리고 클릭한다.
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("ffmpeg") => probe::run_video(),
        Some("who") => probe::who(
            args.get(1).and_then(|v| v.parse().ok()).unwrap_or(0),
            args.get(2).and_then(|v| v.parse().ok()).unwrap_or(0),
            args.get(3).and_then(|v| v.parse().ok()).unwrap_or(10),
        ),
        // `act 초`는 기다린 뒤 시험음을 내며 마우스를 움직이고 누른다.
        Some("act") => probe::act(args.get(1).and_then(|v| v.parse().ok()).unwrap_or(10)),
        // `pace`는 화면이 계속 바뀔 때 장면이 들어오는 간격을 잰다.
        Some("pace") => probe::pace(),
        // `show 초`는 계속 색이 바뀌는 창을 보여 준다. 녹화 시험의 대상이다.
        Some("show") => probe::show(args.get(1).and_then(|v| v.parse().ok()).unwrap_or(30)),
        _ => probe::run(),
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("윈도우에서 실행하는 시험 프로그램입니다");
}
