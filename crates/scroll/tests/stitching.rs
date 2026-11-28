//! 기준 이미지(`fixtures/long_page.png`)를 겹치게 잘라 가상 화면을 만들고,
//! 이어 붙인 결과가 기준 이미지와 픽셀 단위로 같은지 확인한다.
// 이 파일은 전부 테스트 코드라 unwrap을 허용한다.
#![allow(clippy::unwrap_used)]

use std::path::Path;
use std::time::Duration;

use kcapture_core::{Frame, PixelFormat};
use kcapture_scroll::{Options, Outcome, StitchError, Stitched, Stitcher};

const VIEW: usize = 300;

/// BGRA 행으로 된 긴 이미지.
struct Page {
    width: usize,
    data: Vec<u8>,
}

impl Page {
    fn load() -> Self {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/long_page.png");
        let image = image::open(path).unwrap().into_rgba8();
        let width = image.width() as usize;
        let mut data = image.into_raw();
        for pixel in data.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
        Self { width, data }
    }

    fn height(&self) -> usize {
        self.data.len() / (self.width * 4)
    }

    fn rows(&self, from: usize, count: usize) -> &[u8] {
        &self.data[from * self.width * 4..(from + count) * self.width * 4]
    }

    /// 고정 머리글, 본문의 `offset`부터 보이는 부분, 고정 바닥글로 이루어진 화면.
    fn view(&self, offset: usize, header: &[u8], footer: &[u8]) -> Frame {
        let fixed = (header.len() + footer.len()) / (self.width * 4);
        let body = self.rows(offset, VIEW - fixed);
        frame(self.width, [header, body, footer].concat())
    }
}

fn frame(width: usize, data: Vec<u8>) -> Frame {
    let height = data.len() / (width * 4);
    Frame::new(
        width as u32,
        height as u32,
        PixelFormat::Bgra8,
        Duration::ZERO,
        data,
    )
    .unwrap()
}

fn options() -> Options {
    Options {
        fixed_top: None,
        fixed_bottom: None,
        max_height: 30_000,
    }
}

/// 본문과 구별되는 무늬의 고정 영역.
fn band(width: usize, rows: usize, seed: u8) -> Vec<u8> {
    (0..width * rows)
        .flat_map(|i| {
            let v = (i / 7 + i / width * 13) as u8;
            [v.wrapping_add(seed), seed, v, 255]
        })
        .collect()
}

/// 이동량을 바꿔 가며 끝까지 내려가는 위치 목록.
fn offsets(end: usize, steps: &[usize]) -> Vec<usize> {
    let mut list = vec![0];
    for step in steps.iter().cycle() {
        let next = (list[list.len() - 1] + step).min(end);
        list.push(next);
        if next == end {
            break;
        }
    }
    list
}

fn stitch(frames: impl IntoIterator<Item = Frame>, options: Options) -> Stitched<Vec<u8>> {
    let mut frames = frames.into_iter();
    let mut stitcher = Stitcher::new(frames.next().unwrap(), options, Vec::new()).unwrap();
    for next in frames {
        let outcome = stitcher.push(next).unwrap();
        assert!(
            matches!(outcome, Outcome::Appended { .. } | Outcome::Unchanged),
            "{outcome:?}"
        );
    }
    let expected = stitcher.height();
    let result = stitcher.finish().unwrap();
    assert_eq!(result.height, expected);
    result
}

fn assert_same(result: &Stitched<Vec<u8>>, expected: &[u8]) {
    let row = result.width as usize * 4;
    assert_eq!(result.height as usize, expected.len() / row, "높이");
    let first_bad = result
        .output
        .chunks(row)
        .zip(expected.chunks(row))
        .position(|(a, b)| a != b);
    assert_eq!(first_bad, None, "다른 첫 행");
}

#[test]
fn plain_page_matches_pixel_for_pixel() {
    let page = Page::load();
    for steps in [&[210][..], &[1, 2, 3, 250, 7], &[225, 40, 131, 5]] {
        let list = offsets(page.height() - VIEW, steps);
        let result = stitch(list.iter().map(|&o| page.view(o, &[], &[])), options());
        assert_same(&result, &page.data);
    }
}

#[test]
fn fixed_header_and_footer_appear_once() {
    let page = Page::load();
    let header = band(page.width, 36, 200);
    let footer = band(page.width, 22, 90);
    let visible = VIEW - 58;
    let list = offsets(page.height() - visible, &[160, 33, 190]);
    let expected = [&header[..], &page.data, &footer].concat();
    let frames = || list.iter().map(|&o| page.view(o, &header, &footer));
    assert_same(&stitch(frames(), options()), &expected);
    // 설정에서 직접 입력해도 같다.
    let manual = Options {
        fixed_top: Some(36),
        fixed_bottom: Some(22),
        ..options()
    };
    assert_same(&stitch(frames(), manual), &expected);
}

#[test]
fn reaching_the_end_repeats_the_same_screen() {
    let page = Page::load();
    let end = page.height() - VIEW;
    let mut list = offsets(end, &[200]);
    list.extend([end, end, end]);
    let result = stitch(list.iter().map(|&o| page.view(o, &[], &[])), options());
    assert_same(&result, &page.data);
}

#[test]
fn blinking_cursor_does_not_break_overlap() {
    let page = Page::load();
    let list = offsets(page.height() - VIEW, &[190, 120]);
    // 화면마다 번갈아 본문 위에 작은 막대가 나타난다.
    let frames = list.iter().enumerate().map(|(n, &o)| {
        let view = page.view(o, &[], &[]);
        let mut data = view.data().to_vec();
        if n % 2 == 1 {
            for y in 20..32 {
                for x in 100..102 {
                    let i = (y * page.width + x) * 4;
                    data[i..i + 3].copy_from_slice(&[0, 0, 0]);
                }
            }
        }
        frame(page.width, data)
    });
    let result = stitch(frames, options());
    // 깜빡인 자리는 이미 붙인 위쪽 행이므로 결과에는 남지 않는다.
    assert_same(&result, &page.data);
}

#[test]
fn too_fast_scroll_fails_then_recovers() {
    let page = Page::load();
    let view = |o| page.view(o, &[], &[]);
    let mut stitcher = Stitcher::new(view(0), options(), Vec::new()).unwrap();
    assert_eq!(
        stitcher.push(view(150)).unwrap(),
        Outcome::Appended { rows: 150 }
    );
    for failures in 1..=3 {
        assert_eq!(
            stitcher.push(view(700 + failures as usize * 40)).unwrap(),
            Outcome::NoOverlap { failures }
        );
    }
    // 되돌아와 겹치게 하면 이어진다.
    assert_eq!(
        stitcher.push(view(300)).unwrap(),
        Outcome::Appended { rows: 150 }
    );
    let result = stitcher.finish().unwrap();
    assert_same(&result, page.rows(0, 300 + VIEW));
}

#[test]
fn scrolling_back_is_ignored() {
    let page = Page::load();
    let view = |o| page.view(o, &[], &[]);
    let mut stitcher = Stitcher::new(view(100), options(), Vec::new()).unwrap();
    stitcher.push(view(250)).unwrap();
    assert_eq!(stitcher.push(view(180)).unwrap(), Outcome::ScrolledBack);
    assert_eq!(
        stitcher.push(view(330)).unwrap(),
        Outcome::Appended { rows: 80 }
    );
    let result = stitcher.finish().unwrap();
    assert_same(&result, page.rows(100, 230 + VIEW));
}

#[test]
fn stops_at_max_height_and_can_continue() {
    let page = Page::load();
    let header = band(page.width, 30, 10);
    let footer = band(page.width, 20, 140);
    let view = |o| page.view(o, &header, &footer);
    let limited = Options {
        max_height: 500,
        ..options()
    };
    let mut stitcher = Stitcher::new(view(0), limited, Vec::new()).unwrap();
    stitcher.push(view(150)).unwrap();
    assert_eq!(
        stitcher.push(view(300)).unwrap(),
        Outcome::MaxHeight { rows: 50 }
    );
    assert_eq!(stitcher.height(), 500);
    stitcher.set_max_height(30_000);
    stitcher.push(view(300)).unwrap();
    let result = stitcher.finish().unwrap();
    // 늘린 뒤에는 잘렸던 행부터 빠짐없이 이어진다. 잘린 50행은 한 번만 있어야 한다.
    let expected = [&header[..], page.rows(0, 300 + VIEW - 50), &footer].concat();
    assert_same(&result, &expected);
}

#[test]
fn unmoved_screen_is_returned_as_is() {
    let page = Page::load();
    let result = stitch([page.view(0, &[], &[]), page.view(0, &[], &[])], options());
    assert_same(&result, page.rows(0, VIEW));
}

#[test]
fn different_size_is_an_error() {
    let page = Page::load();
    let mut stitcher = Stitcher::new(page.view(0, &[], &[]), options(), Vec::new()).unwrap();
    let other = frame(page.width, page.rows(0, 100).to_vec());
    assert!(matches!(
        stitcher.push(other),
        Err(StitchError::SizeChanged)
    ));
}
