use std::sync::atomic::{AtomicU8, AtomicU32, Ordering};

use windows::Win32::Foundation::HANDLE;
use windows::Win32::Graphics::Gdi::{
    BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
    DeleteDC, DeleteObject, GdiFlush, GetObjectW, HBITMAP, SelectObject,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_LBUTTON, VK_MBUTTON, VK_RBUTTON,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CURSOR_SHOWING, CURSORINFO, CopyImage, DI_NORMAL, DestroyCursor, DrawIconEx, GetCursorInfo,
    GetIconInfo, GetSystemMetrics, HCURSOR, HICON, ICONINFO, IDC_ARROW, IMAGE_CURSOR,
    LR_COPYFROMRESOURCE, LoadCursorW, SM_SWAPBUTTON,
};

use super::CursorImage;

/// 배율 1에서 커서 그림의 한 변(픽셀).
const BASE_SIDE: f64 = 32.0;
/// 그림 하나의 최대 한 변. 잘못된 값으로 큰 메모리를 쓰지 않게 한다.
const MAX_SIDE: f64 = 512.0;

/// 비트맵의 가로·세로.
fn bitmap_size(bitmap: HBITMAP) -> Option<(u32, u32)> {
    let mut info = BITMAP::default();
    // SAFETY: 비트맵 정보를 그 크기의 구조체에 받는다.
    let read = unsafe {
        GetObjectW(
            bitmap.into(),
            size_of::<BITMAP>() as i32,
            Some((&raw mut info).cast()),
        )
    };
    (read > 0).then_some((
        u32::try_from(info.bmWidth).ok()?,
        u32::try_from(info.bmHeight).ok()?,
    ))
}

/// 커서의 원래 크기와 가리키는 점.
fn original(cursor: HCURSOR) -> Option<((u32, u32), (u32, u32))> {
    let mut icon = ICONINFO::default();
    // SAFETY: 커서 정보를 받는다. 함께 받는 비트맵 둘은 아래에서 지운다.
    unsafe { GetIconInfo(HICON(cursor.0), &mut icon) }.ok()?;
    let size = if icon.hbmColor.is_invalid() {
        // 흑백 커서의 가림 비트맵은 위아래 두 장이 붙어 있다.
        bitmap_size(icon.hbmMask).map(|(w, h)| (w, h / 2))
    } else {
        bitmap_size(icon.hbmColor)
    };
    for bitmap in [icon.hbmColor, icon.hbmMask] {
        if !bitmap.is_invalid() {
            // SAFETY: GetIconInfo가 만든 비트맵을 한 번 지운다.
            let _ = unsafe { DeleteObject(bitmap.into()) };
        }
    }
    size.map(|size| (size, (icon.xHotspot, icon.yHotspot)))
}

/// `background` 색으로 채운 `side`×`side` 판에 커서를 그린 BGRA 픽셀.
fn draw(cursor: HCURSOR, side: i32, background: u8) -> Option<Vec<u8>> {
    let length = side as usize * side as usize * 4;
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: side,
            // 음수 높이는 위에서 아래로 놓이는 그림이다.
            biHeight: -side,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: 만든 장치 문맥과 비트맵은 이 함수 안에서만 쓰고 모두 지운다. `bits`는 비트맵이
    // 살아 있는 동안 `length` 바이트가 유효하다.
    unsafe {
        let dc = CreateCompatibleDC(None);
        if dc.is_invalid() {
            return None;
        }
        let mut bits = std::ptr::null_mut();
        let picture = match CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) {
            Ok(picture) if !bits.is_null() => picture,
            _ => {
                let _ = DeleteDC(dc);
                return None;
            }
        };
        let old = SelectObject(dc, picture.into());
        let canvas = std::slice::from_raw_parts_mut(bits.cast::<u8>(), length);
        canvas.fill(background);
        let drawn = DrawIconEx(dc, 0, 0, HICON(cursor.0), side, side, 0, None, DI_NORMAL);
        let _ = GdiFlush();
        let result = drawn.is_ok().then(|| canvas.to_vec());
        SelectObject(dc, old);
        let _ = DeleteObject(picture.into());
        let _ = DeleteDC(dc);
        result
    }
}

/// 검은 판과 흰 판에 그린 결과로 투명도를 구한다. 색에는 투명도가 곱해진 값이 된다. 배경을
/// 뒤집는 점(글자 입력 커서 등)은 검은색 점으로 만든다.
fn with_alpha(black: &[u8], white: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(black.len());
    for (b, w) in black
        .as_chunks::<4>()
        .0
        .iter()
        .zip(white.as_chunks::<4>().0)
    {
        let spread = i32::from(w[1]) - i32::from(b[1]);
        if spread < 0 {
            out.extend_from_slice(&[0, 0, 0, 255]);
        } else {
            let alpha = 255 - spread.min(255) as u8;
            out.extend_from_slice(&[b[0].min(alpha), b[1].min(alpha), b[2].min(alpha), alpha]);
        }
    }
    out
}

fn picture(cursor: HCURSOR, scale: f64) -> Option<CursorImage> {
    let side = (BASE_SIDE * scale).round();
    if !(1.0..=MAX_SIDE).contains(&side) {
        return None;
    }
    let side = side as i32;
    let ((width, height), hot) = original(cursor)?;
    // 원하는 크기로 다시 불러오면 선명하다. 안 되면 원래 그림을 늘린다.
    // SAFETY: 살아 있는 커서를 복사한다. 새로 만든 것은 아래에서 지운다.
    let sharp = unsafe {
        CopyImage(
            HANDLE(cursor.0),
            IMAGE_CURSOR,
            side,
            side,
            LR_COPYFROMRESOURCE,
        )
    }
    .ok()
    .map(|handle| HCURSOR(handle.0));
    let source = sharp.unwrap_or(cursor);
    let drawn = draw(source, side, 0).zip(draw(source, side, 255));
    if let Some(copy) = sharp {
        // SAFETY: CopyImage가 만든 커서를 한 번 지운다.
        let _ = unsafe { DestroyCursor(copy) };
    }
    let (black, white) = drawn?;
    let point = |v: u32, from: u32| {
        (u64::from(v) * side as u64 / u64::from(from.max(1))).min(side as u64 - 1) as u32
    };
    Some(CursorImage {
        width: side as u32,
        height: side as u32,
        hot: (point(hot.0, width), point(hot.1, height)),
        data: with_alpha(&black, &white),
    })
}

/// 지금 화면에 보이는 커서 모양. `scale`은 화면 좌표 1에 해당하는 픽셀 수다.
///
/// 윈도우가 커서를 숨긴 상태(글자를 입력하는 동안 등)이거나 알려 주지 않으면 기본 화살표를 준다.
/// 영상에서 커서 위치를 늘 알 수 있게 하기 위해서다. 그림을 만들 수 없으면 `None`이다.
pub fn cursor_image(scale: f64) -> Option<CursorImage> {
    let mut info = CURSORINFO {
        cbSize: size_of::<CURSORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: 크기를 채운 구조체에 결과를 받는다.
    let read = unsafe { GetCursorInfo(&mut info) };
    let shown = read.is_ok() && info.flags.0 & CURSOR_SHOWING.0 != 0 && !info.hCursor.is_invalid();
    let cursor = if shown {
        info.hCursor
    } else {
        // SAFETY: 시스템이 가진 화살표 커서를 얻는다. 지우지 않는다.
        unsafe { LoadCursorW(None, IDC_ARROW) }.ok()?
    };
    picture(cursor, scale)
}

/// (지금 눌려 있는지, 지난번 확인 뒤에 눌린 적이 있는지)
fn key(code: u16) -> (bool, bool) {
    // SAFETY: 값만 읽는 함수다.
    let state = unsafe { GetAsyncKeyState(i32::from(code)) };
    (state < 0, state & 1 != 0)
}

/// 로그인한 뒤가 아니라 이 프로그램이 확인하기 시작한 뒤의 클릭 횟수. 이전 값과 다르면 그사이에
/// 클릭이 있었다. 자주 불러야 놓치지 않는다.
pub fn click_count() -> u32 {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    static HELD: AtomicU8 = AtomicU8::new(0);
    let mut held = 0u8;
    let mut pressed_since = false;
    for (bit, code) in [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON].iter().enumerate() {
        let (down, since) = key(code.0);
        held |= u8::from(down) << bit;
        pressed_since |= since;
    }
    let newly = held & !HELD.swap(held, Ordering::SeqCst) != 0;
    if newly || pressed_since {
        COUNT.fetch_add(1, Ordering::SeqCst);
    }
    COUNT.load(Ordering::SeqCst)
}

/// 지금 마우스의 주 버튼(오른손잡이는 왼쪽)을 누르고 있는지 여부.
pub fn button_down() -> bool {
    // SAFETY: 값만 읽는 함수다.
    let swapped = unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0;
    key(if swapped { VK_RBUTTON.0 } else { VK_LBUTTON.0 }).0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alpha_comes_from_two_backgrounds() {
        // 투명, 불투명 빨강, 뒤집는 점.
        let black = [0, 0, 0, 0, 0, 0, 255, 0, 255, 255, 255, 0];
        let white = [255, 255, 255, 0, 0, 0, 255, 0, 0, 0, 0, 0];
        assert_eq!(
            with_alpha(&black, &white),
            [0, 0, 0, 0, 0, 0, 255, 255, 0, 0, 0, 255]
        );
    }

    #[test]
    fn draws_a_cursor_at_the_requested_size() {
        let Some(image) = cursor_image(2.0) else {
            panic!("커서 그림을 만들지 못했습니다");
        };
        // 가장자리를 다듬은 커서는 투명도가 255에 조금 못 미친다.
        let solid = image.data.chunks(4).filter(|p| p[3] >= 250).count();
        let clear = image.data.chunks(4).filter(|p| p[3] == 0).count();
        assert_eq!((image.width, image.height), (64, 64));
        assert!(solid > 50 && clear > 1000, "불투명 {solid}, 투명 {clear}");
    }
}
