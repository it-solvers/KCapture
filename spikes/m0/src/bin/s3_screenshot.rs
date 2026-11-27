//! 시험 3: 모니터 전체 스크린샷 1장을 세 방식으로 찍어 크기를 비교한다.
use m0::{sck, Res};
use screencapturekit::prelude::*;
use screencapturekit::shareable_content::SCShareableContentInfo;
use std::time::Instant;
use xcap::image::RgbaImage;

fn save(name: &str, w: usize, h: usize, rgba: Vec<u8>, ms: u128) -> Res<()> {
    let img = RgbaImage::from_raw(w as u32, h as u32, rgba).ok_or("픽셀 수 불일치")?;
    let path = format!("out/s3_{name}.png");
    img.save(&path)?;
    println!("{name}: {w}x{h}, 캡처 {ms}ms, 저장 {path}");
    Ok(())
}

fn main() -> Res<()> {
    std::fs::create_dir_all("out")?;
    let mode = core_graphics::display::CGDisplay::main()
        .display_mode()
        .ok_or("화면 모드 조회 실패")?;
    let (pw, ph) = (mode.pixel_width() as u32, mode.pixel_height() as u32);
    println!(
        "CoreGraphics 화면 모드: 점 {}x{}, 픽셀 {pw}x{ph}",
        mode.width(),
        mode.height()
    );

    for m in xcap::Monitor::all()? {
        println!(
            "xcap 모니터: {}x{} 배율 {}",
            m.width()?,
            m.height()?,
            m.scale_factor()?
        );
        let t = Instant::now();
        let img = m.capture_image()?;
        let ms = t.elapsed().as_millis();
        let (w, h) = (img.width() as usize, img.height() as usize);
        save("xcap", w, h, img.into_raw(), ms)?;
    }

    let (_, display) = sck::main_display()?;
    let filter = SCContentFilter::create()
        .with_display(&display)
        .with_excluding_windows(&[])
        .build()?;
    if let Some(info) = SCShareableContentInfo::for_filter(&filter) {
        println!(
            "SCK 정보: 배율 {} 픽셀 {:?}",
            info.point_pixel_scale(),
            info.pixel_size()
        );
    }
    let config = SCStreamConfiguration::new()
        .with_width(pw)
        .with_height(ph)
        .with_pixel_format(PixelFormat::BGRA)
        .with_shows_cursor(false);
    let t = Instant::now();
    let i = sck::screenshot(&filter, &config)?;
    save(
        "sck_screenshot",
        i.width,
        i.height,
        i.rgba,
        t.elapsed().as_millis(),
    )?;
    let t = Instant::now();
    let i = sck::stream_frame(&filter, &config)?;
    save(
        "sck_stream",
        i.width,
        i.height,
        i.rgba,
        t.elapsed().as_millis(),
    )?;
    Ok(())
}
