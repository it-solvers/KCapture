//! 시험 4: 특정 창 제외와 커서 숨김을 스크린샷·영상 프레임·xcap에서 확인한다.
use core_graphics::display::CGDisplay;
use core_graphics::geometry::CGPoint;
use m0::panel::{count_other, Panel};
use m0::{sck, Res};
use screencapturekit::prelude::*;
use std::time::Duration;

/// 창 안쪽(가장자리 4픽셀 제외)의 사각형(픽셀).
type Area = (usize, usize, usize, usize);

fn report(label: &str, rgba: &[u8], width: usize, a: Area) {
    let (other, total) = count_other(rgba, width, a.0, a.1, a.2, a.3);
    println!(
        "{label}: 창 영역 {total}px 중 자홍색 아님 {other}px ({:.2}%)",
        100.0 * other as f64 / total.max(1) as f64
    );
}

fn run(sharing_none: bool) -> Res<()> {
    println!(
        "== 창 공유 속성: {}",
        if sharing_none { "none" } else { "기본" }
    );
    let panel = Panel::open(20, sharing_none)?;
    std::thread::sleep(Duration::from_millis(1500));
    let (content, display) = sck::main_display()?;
    let window = content
        .windows()
        .into_iter()
        .find(|w| w.window_id() == panel.window_id);
    println!(
        "공유 목록에서 창 발견: {}, 화면 표시 중: {:?}",
        window.is_some(),
        window.as_ref().map(SCWindow::is_on_screen)
    );

    let mode = CGDisplay::main()
        .display_mode()
        .ok_or("화면 모드 조회 실패")?;
    let scale = mode.pixel_width() as f64 / mode.width() as f64;
    // 창 위치는 아래 기준 좌표(400,400)·크기 600x400이므로 위 기준으로 바꾼다.
    let top = mode.height() as f64 - 800.0;
    let area: Area = (
        (400.0 * scale) as usize + 4,
        (top * scale) as usize + 4,
        (600.0 * scale) as usize - 8,
        (400.0 * scale) as usize - 8,
    );
    CGDisplay::warp_mouse_cursor_position(CGPoint::new(700.0, top + 200.0))
        .map_err(|e| format!("커서 이동 실패: {e}"))?;
    std::thread::sleep(Duration::from_millis(500));

    let monitor = xcap::Monitor::all()?
        .into_iter()
        .next()
        .ok_or("모니터 없음")?;
    let img = monitor.capture_image()?;
    let w = img.width() as usize;
    report("xcap", img.as_raw(), w, area);

    for (name, exclude, cursor) in [
        ("포함+커서 보임", false, true),
        ("포함+커서 숨김", false, false),
        ("제외+커서 숨김", true, false),
    ] {
        let list: Vec<&SCWindow> = match (&window, exclude) {
            (Some(win), true) => vec![win],
            (None, true) => {
                println!("{name}: 창을 찾지 못해 건너뜀");
                continue;
            }
            _ => Vec::new(),
        };
        let filter = SCContentFilter::create()
            .with_display(&display)
            .with_excluding_windows(&list)
            .build()?;
        let config = SCStreamConfiguration::new()
            .with_width(mode.pixel_width() as u32)
            .with_height(mode.pixel_height() as u32)
            .with_pixel_format(PixelFormat::BGRA)
            .with_shows_cursor(cursor);
        let shot = sck::screenshot(&filter, &config)?;
        report(
            &format!("SCK 스크린샷 {name}"),
            &shot.rgba,
            shot.width,
            area,
        );
        let frame = sck::stream_frame(&filter, &config)?;
        report(
            &format!("SCK 영상 프레임 {name}"),
            &frame.rgba,
            frame.width,
            area,
        );
    }
    Ok(())
}

fn main() -> Res<()> {
    run(false)?;
    run(true)
}
