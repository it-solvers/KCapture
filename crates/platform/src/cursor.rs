//! 영상에 그려 넣을 마우스 커서 모양과 클릭 감지. 별도 권한 없이 읽는다.

/// 커서 그림. 파랑, 초록, 빨강, 투명도 순서이며 색에는 투명도가 곱해져 있다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CursorImage {
    /// 가로 픽셀 수.
    pub width: u32,
    /// 세로 픽셀 수.
    pub height: u32,
    /// 그림 안에서 실제로 가리키는 점.
    pub hot: (u32, u32),
    /// 픽셀 데이터(위에서 아래로).
    pub data: Vec<u8>,
}

#[cfg(target_os = "macos")]
mod mac {
    use core_graphics::base::{kCGBitmapByteOrder32Little, kCGImageAlphaPremultipliedFirst};
    use core_graphics::color_space::CGColorSpace;
    use core_graphics::context::CGContext;
    use core_graphics::geometry::{CGPoint, CGRect, CGSize};
    use core_graphics::image::CGImage;
    use core_graphics::sys::CGImage as CGImageRaw;
    use objc2::encode::{Encode, Encoding, RefEncode};
    use objc2::rc::autoreleasepool;
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};

    use std::sync::atomic::{AtomicBool, Ordering};

    use super::CursorImage;

    /// 그림 하나의 최대 한 변(픽셀). 잘못된 값으로 큰 메모리를 쓰지 않게 한다.
    const MAX_SIDE: f64 = 512.0;
    /// `kCGEventSourceStateCombinedSessionState`.
    const SESSION: i32 = 0;
    /// 왼쪽, 오른쪽, 그 밖의 버튼을 누르는 입력의 종류.
    const DOWN_EVENTS: [u32; 3] = [1, 3, 25];

    #[link(name = "AppKit", kind = "framework")]
    unsafe extern "C" {}

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventSourceButtonState(state: i32, button: u32) -> bool;
        fn CGEventSourceCounterForEventType(state: i32, event: u32) -> u32;
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Point {
        x: f64,
        y: f64,
    }

    // SAFETY: NSPoint, NSSize, NSRect의 메모리 배치와 같다.
    unsafe impl Encode for Point {
        const ENCODING: Encoding = Encoding::Struct("CGPoint", &[f64::ENCODING, f64::ENCODING]);
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Size {
        width: f64,
        height: f64,
    }

    // SAFETY: NSSize와 같은 배치다.
    unsafe impl Encode for Size {
        const ENCODING: Encoding = Encoding::Struct("CGSize", &[f64::ENCODING, f64::ENCODING]);
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct NsRect {
        origin: Point,
        size: Size,
    }

    // SAFETY: NSRect와 같은 배치다.
    unsafe impl Encode for NsRect {
        const ENCODING: Encoding = Encoding::Struct("CGRect", &[Point::ENCODING, Size::ENCODING]);
    }

    // SAFETY: 위 구조체를 가리키는 포인터의 표기다.
    unsafe impl RefEncode for NsRect {
        const ENCODING_REF: Encoding = Encoding::Pointer(&Self::ENCODING);
    }

    /// `CGImageRef`가 가리키는 형식.
    #[repr(C)]
    struct OpaqueImage {
        _private: [u8; 0],
    }

    // SAFETY: 내용을 모르는 CGImage 구조체를 가리키는 포인터로만 쓴다.
    unsafe impl RefEncode for OpaqueImage {
        const ENCODING_REF: Encoding = Encoding::Pointer(&Encoding::Struct("CGImage", &[]));
    }

    pub fn current(scale: f64) -> Option<CursorImage> {
        use foreign_types_shared::ForeignType;

        autoreleasepool(|_| {
            // SAFETY: AppKit의 공개 메서드를 문서의 형식대로 부른다. 돌려받는 객체는 자동 해제
            // 목록이 유지하며, 이 블록 안에서만 쓴다.
            let (image, size, hot) = unsafe {
                let cursor: *mut AnyObject = msg_send![class!(NSCursor), currentSystemCursor];
                let cursor = cursor.as_ref()?;
                let picture: *mut AnyObject = msg_send![cursor, image];
                let picture = picture.as_ref()?;
                let size: Size = msg_send![picture, size];
                let hot: Point = msg_send![cursor, hotSpot];
                let width = (size.width * scale).round();
                let height = (size.height * scale).round();
                if !(1.0..=MAX_SIDE).contains(&width) || !(1.0..=MAX_SIDE).contains(&height) {
                    return None;
                }
                // 원하는 크기를 알려 주면 가장 선명한 그림을 골라 준다.
                let mut wanted = NsRect {
                    origin: Point { x: 0.0, y: 0.0 },
                    size: Size { width, height },
                };
                let none: *const AnyObject = std::ptr::null();
                let image: *mut OpaqueImage = msg_send![
                    picture,
                    CGImageForProposedRect: &mut wanted,
                    context: none,
                    hints: none
                ];
                if image.is_null() {
                    return None;
                }
                // 돌려받은 그림은 우리가 소유하지 않으므로 참조를 늘려 담는다.
                CFRetain(image.cast());
                (
                    CGImage::from_ptr(image.cast::<CGImageRaw>()),
                    (width as usize, height as usize),
                    hot,
                )
            };
            let (width, height) = size;
            let mut context = CGContext::create_bitmap_context(
                None,
                width,
                height,
                8,
                width * 4,
                &CGColorSpace::create_device_rgb(),
                kCGImageAlphaPremultipliedFirst | kCGBitmapByteOrder32Little,
            );
            context.draw_image(
                CGRect::new(
                    &CGPoint::new(0.0, 0.0),
                    &CGSize::new(width as f64, height as f64),
                ),
                &image,
            );
            let data = context.data().get(..width * height * 4)?.to_vec();
            let point = |v: f64, max: usize| ((v * scale).round().max(0.0) as usize).min(max - 1);
            Some(CursorImage {
                width: u32::try_from(width).ok()?,
                height: u32::try_from(height).ok()?,
                hot: (
                    u32::try_from(point(hot.x, width)).ok()?,
                    u32::try_from(point(hot.y, height)).ok()?,
                ),
                data,
            })
        })
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFRetain(object: *const std::ffi::c_void) -> *const std::ffi::c_void;
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGMainDisplayID() -> u32;
        fn CGDisplayHideCursor(display: u32) -> i32;
        fn CGDisplayShowCursor(display: u32) -> i32;
        fn CGCursorIsVisible() -> i32;
        // 공개되지 않은 함수다. 앞에 있지 않은 프로그램도 커서를 숨길 수 있게 하는 데 쓴다.
        fn _CGSDefaultConnection() -> i32;
        fn CGSSetConnectionProperty(
            connection: i32,
            target: i32,
            key: *const std::ffi::c_void,
            value: *const std::ffi::c_void,
        ) -> i32;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        static kCFBooleanTrue: *const std::ffi::c_void;
    }

    /// 커서를 숨기거나 되돌린다. 숨긴 횟수만큼 되돌려야 하므로 상태가 바뀔 때만 OS에 알린다.
    /// 다른 프로그램이 앞으로 나오면 OS가 커서를 다시 보이므로, 그때는 다시 숨긴다.
    pub fn hide(hidden: bool) -> bool {
        static HIDDEN: AtomicBool = AtomicBool::new(false);
        // SAFETY: 값만 읽는 함수다.
        let shown_again = hidden && unsafe { CGCursorIsVisible() } != 0;
        if HIDDEN.swap(hidden, Ordering::SeqCst) == hidden {
            if !shown_again {
                return true;
            }
            // SAFETY: 값만 받는 함수다. 숨긴 횟수를 한 번으로 맞추고 아래에서 다시 숨긴다.
            unsafe { CGDisplayShowCursor(CGMainDisplayID()) };
        }
        autoreleasepool(|_| {
            // SAFETY: NSString은 CFString과 바꿔 쓸 수 있고 이 블록 동안 살아 있다. 나머지는
            // 값만 받는 함수다. 실패하면 커서가 숨지 않을 뿐이며, 프로그램이 끝나면 OS가
            // 커서를 되돌린다.
            unsafe {
                if hidden {
                    let key: *const AnyObject = msg_send![
                        class!(NSString),
                        stringWithUTF8String: c"SetsCursorInBackground".as_ptr()
                    ];
                    let connection = _CGSDefaultConnection();
                    CGSSetConnectionProperty(connection, connection, key.cast(), kCFBooleanTrue);
                    CGDisplayHideCursor(CGMainDisplayID()) == 0
                } else {
                    CGDisplayShowCursor(CGMainDisplayID()) == 0
                }
            }
        })
    }

    pub fn button_down() -> bool {
        // SAFETY: 값만 읽는 함수이며 인자는 정해진 상수다(0은 왼쪽 버튼).
        unsafe { CGEventSourceButtonState(SESSION, 0) }
    }

    pub fn clicks() -> u32 {
        DOWN_EVENTS.iter().fold(0u32, |sum, &event| {
            // SAFETY: 값만 읽는 함수이며 인자는 정해진 상수다.
            sum.wrapping_add(unsafe { CGEventSourceCounterForEventType(SESSION, event) })
        })
    }
}

#[cfg(windows)]
mod win;

#[cfg(windows)]
pub use win::{button_down, click_count, cursor_image};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::{button_down, click_count, cursor_image, set_cursor_hidden};

/// 지금 화면에 보이는 커서 모양. `scale`은 화면 좌표 1에 해당하는 픽셀 수다.
///
/// 읽을 수 없으면 `None`이다.
#[cfg(target_os = "macos")]
pub fn cursor_image(scale: f64) -> Option<CursorImage> {
    mac::current(scale)
}

/// 로그인한 뒤 지금까지 마우스 버튼을 누른 횟수. 이전 값과 다르면 그사이에 클릭이 있었다.
#[cfg(target_os = "macos")]
pub fn click_count() -> u32 {
    mac::clicks()
}

/// 지금 마우스 왼쪽 버튼을 누르고 있는지 여부.
#[cfg(target_os = "macos")]
pub fn button_down() -> bool {
    mac::button_down()
}

/// 다른 프로그램을 쓰는 중에도 마우스 커서를 숨기거나(`true`) 되돌린다. 성공하면 참이다.
///
/// macOS의 공개되지 않은 기능을 쓰므로 OS가 바뀌면 안 될 수 있다.
#[cfg(target_os = "macos")]
pub fn set_cursor_hidden(hidden: bool) -> bool {
    mac::hide(hidden)
}

/// 커서를 숨긴다. 윈도우는 다른 프로그램 위의 커서를 안전하게 숨길 방법이 없어 원래 커서가 함께
/// 보인다(영상에는 들어가지 않는다).
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub fn set_cursor_hidden(_hidden: bool) -> bool {
    false
}

/// 커서 모양. 이 운영체제에서는 아직 지원하지 않는다.
#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
pub fn cursor_image(_scale: f64) -> Option<CursorImage> {
    None
}

/// 버튼 상태. 이 운영체제에서는 아직 지원하지 않는다.
#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
pub fn button_down() -> bool {
    false
}

/// 클릭 횟수. 이 운영체제에서는 아직 지원하지 않는다.
#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
pub fn click_count() -> u32 {
    0
}
