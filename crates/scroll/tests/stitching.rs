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
    for (n, next) in frames.enumerate() {
        let outcome = stitcher.push(next).unwrap();
        assert!(
            matches!(outcome, Outcome::Appended { .. } | Outcome::Unchanged),
            "{n}번째 화면: {outcome:?}"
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
    // 이동량은 정확해야 한다. 깜빡이는 막대가 있는 행만 다를 수 있다.
    assert_eq!(result.height as usize, page.height());
    let different = different_rows(&result, &page.data);
    // 막대(12행)는 화면의 두 번에 한 번만 있다.
    let limit = 12 * list.len().div_ceil(2);
    assert!(different <= limit, "{different}행이 다르다(한도 {limit})");
}

fn different_rows(result: &Stitched<Vec<u8>>, expected: &[u8]) -> usize {
    let row = result.width as usize * 4;
    result
        .output
        .chunks(row)
        .zip(expected.chunks(row))
        .filter(|(a, b)| a != b)
        .count()
}

/// 화면의 일부 사각형을 칠한다.
fn paint(
    view: &Frame,
    x: std::ops::Range<usize>,
    y: std::ops::Range<usize>,
    color: impl Fn(usize, usize) -> u8,
) -> Frame {
    let width = view.width() as usize;
    let mut data = view.data().to_vec();
    for row in y {
        for column in x.clone() {
            let i = (row * width + column) * 4;
            let v = color(column, row);
            data[i..i + 3].copy_from_slice(&[v, v / 2, 255 - v]);
        }
    }
    frame(width, data)
}

#[test]
fn pictures_that_appear_late_are_filled_in() {
    let page = Page::load();
    let view = |o| page.view(o, &[], &[]);
    // 새로 보이는 아래쪽 절반이 아직 비어 있는 화면. 제자리에서 채워진 뒤 다시 스크롤한다.
    let blank = |o| paint(&view(o), 0..page.width, 150..VIEW, |_, _| 30);
    let mut frames = vec![view(0)];
    for offset in [120, 240, 360, 480, 600] {
        frames.push(blank(offset));
        frames.push(view(offset));
    }
    let result = stitch(frames, options());
    assert_same(&result, page.rows(0, 600 + VIEW));
}

#[test]
fn late_pictures_while_scrolling_do_not_stop_stitching() {
    let page = Page::load();
    let view = |o| page.view(o, &[], &[]);
    // 멈추지 않고 내리는 동안 화면마다 아래쪽 40%가 비어 있다.
    let mut frames = vec![view(0)];
    frames.extend((1..=12).map(|n| paint(&view(n * 60), 0..page.width, 180..VIEW, |_, _| 30)));
    frames.push(view(12 * 60));
    let result = stitch(frames, options());
    assert_same(&result, page.rows(0, 720 + VIEW));
}

#[test]
fn playing_video_and_fixed_side_menu_are_tolerated() {
    let page = Page::load();
    let offsets = offsets(page.height() - VIEW, &[130, 90]);
    let frames = offsets.iter().enumerate().map(|(n, &o)| {
        // 왼쪽 40픽셀은 움직이지 않는 옆 메뉴, 오른쪽 아래는 화면마다 바뀌는 영상.
        let menu = paint(&page.view(o, &[], &[]), 0..40, 0..VIEW, |x, y| {
            (x * 5 + y * 3) as u8
        });
        paint(&menu, 150..230, 90..170, move |x, y| {
            (x * 7 + y * 11 + n * 53) as u8
        })
    });
    let result = stitch(frames, options());
    assert_eq!(result.height as usize, page.height());
    // 메뉴와 영상 바깥의 열은 기준 이미지와 같아야 한다.
    let row = page.width * 4;
    let same_columns = result
        .output
        .chunks(row)
        .zip(page.data.chunks(row))
        .all(|(a, b)| a[40 * 4..150 * 4] == b[40 * 4..150 * 4]);
    assert!(same_columns);
}

#[test]
fn slightly_different_rendering_still_matches() {
    let page = Page::load();
    let list = offsets(page.height() - VIEW, &[140]);
    // 화면마다 모든 색이 1씩 다르다.
    let frames = list.iter().enumerate().map(|(n, &o)| {
        let view = page.view(o, &[], &[]);
        let data = view
            .data()
            .iter()
            .enumerate()
            .map(|(i, &v)| if i % 4 == 3 { v } else { v ^ (n % 2) as u8 })
            .collect();
        frame(page.width, data)
    });
    assert_eq!(stitch(frames, options()).height as usize, page.height());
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
