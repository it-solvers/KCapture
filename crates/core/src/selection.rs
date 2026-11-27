//! 영역 선택(F2)과 고정 크기(F3)의 좌표 계산. 모든 결과는 이미지의 물리 픽셀 좌표다.
//!
//! 화면 좌표(배율 적용 전)와 물리 픽셀의 변환은 [`view_to_image`]와
//! 그 역변환인 [`image_to_view`]에서만 한다.

use std::str::FromStr;

use crate::Rect;

/// 이미지(모니터)의 물리 픽셀 크기.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Size {
    /// 가로.
    pub w: u32,
    /// 세로.
    pub h: u32,
}

/// 화면 좌표의 한 점을 이미지의 물리 픽셀 경계 좌표로 바꾼다.
///
/// `view`는 이미지가 꽉 차게 표시되는 화면 영역의 크기다. 결과는 `0..=크기`로 제한한다.
pub fn view_to_image(point: (f64, f64), view: (f64, f64), image: Size) -> (i32, i32) {
    let axis = |value: f64, view: f64, size: u32| {
        if view <= 0.0 {
            return 0;
        }
        (value * f64::from(size) / view)
            .round()
            .clamp(0.0, f64::from(size)) as i32
    };
    (
        axis(point.0, view.0, image.w),
        axis(point.1, view.1, image.h),
    )
}

/// 물리 픽셀 길이가 화면에서 차지하는 길이.
pub fn image_to_view(length: (u32, u32), view: (f64, f64), image: Size) -> (f64, f64) {
    let axis = |value: u32, view: f64, size: u32| {
        if size == 0 {
            0.0
        } else {
            f64::from(value) * view / f64::from(size)
        }
    };
    (
        axis(length.0, view.0, image.w),
        axis(length.1, view.1, image.h),
    )
}

/// 드래그로 하려는 일.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DragKind {
    /// 새 사각형 그리기.
    New,
    /// 사각형 옮기기.
    Move,
    /// 손잡이로 크기 바꾸기. 참인 변이 마우스를 따라간다.
    Resize {
        /// 왼쪽 변.
        left: bool,
        /// 오른쪽 변.
        right: bool,
        /// 위쪽 변.
        top: bool,
        /// 아래쪽 변.
        bottom: bool,
    },
}

impl FromStr for DragKind {
    type Err = &'static str;

    /// `new`, `move`, 방위 이름(`n`, `se` 등)을 읽는다.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "new" => Ok(Self::New),
            "move" => Ok(Self::Move),
            "n" | "s" | "e" | "w" | "ne" | "nw" | "se" | "sw" => Ok(Self::Resize {
                left: s.contains('w'),
                right: s.contains('e'),
                top: s.contains('n'),
                bottom: s.contains('s'),
            }),
            _ => Err("알 수 없는 드래그 종류입니다"),
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Drag {
    kind: DragKind,
    start: (i32, i32),
    original: Option<Rect>,
}

#[derive(Debug, Clone, Copy)]
struct Fixed {
    size: Size,
    locked: bool,
}

/// 한 모니터 위의 선택 상태.
#[derive(Debug, Clone)]
pub struct Selector {
    bounds: Size,
    rect: Option<Rect>,
    drag: Option<Drag>,
    fixed: Option<Fixed>,
    pointer: Option<(i32, i32)>,
}

impl Selector {
    /// `bounds` 크기의 이미지 위에 빈 선택 상태를 만든다.
    pub fn new(bounds: Size) -> Self {
        Self {
            bounds,
            rect: None,
            drag: None,
            fixed: None,
            pointer: None,
        }
    }

    /// 이미지 크기.
    pub fn bounds(&self) -> Size {
        self.bounds
    }

    /// 지금 선택한 사각형.
    pub fn rect(&self) -> Option<Rect> {
        self.rect
    }

    /// 고정 크기 방식인지 여부.
    pub fn is_fixed(&self) -> bool {
        self.fixed.is_some()
    }

    /// 고정 크기 틀의 위치가 정해졌는지 여부.
    pub fn is_locked(&self) -> bool {
        self.fixed.is_some_and(|f| f.locked)
    }

    /// 고정 크기 틀의 크기. 고정 크기 방식이 아니면 `None`.
    pub fn fixed_size(&self) -> Option<Size> {
        self.fixed.map(|f| f.size)
    }

    /// 선택을 지운다. 고정 크기 방식은 유지하되 위치 고정을 푼다.
    pub fn clear(&mut self) {
        self.rect = None;
        self.drag = None;
        self.pointer = None;
        if let Some(fixed) = &mut self.fixed {
            fixed.locked = false;
        }
    }

    /// 드래그로 고르는 방식으로 바꾼다.
    pub fn use_region(&mut self) {
        if self.fixed.take().is_some() {
            self.rect = None;
        }
        self.drag = None;
    }

    /// 고정 크기 방식으로 바꾸거나 크기를 바꾼다. 이미지보다 커서 줄였으면 `true`.
    pub fn use_fixed(&mut self, size: Size) -> bool {
        let fitted = Size {
            w: size.w.clamp(1, self.bounds.w.max(1)),
            h: size.h.clamp(1, self.bounds.h.max(1)),
        };
        let locked = self.is_locked();
        // 이미 고정 크기였으면 왼쪽 위를 유지하고, 처음이면 마우스나 화면 가운데에 놓는다.
        let top_left = match self.rect.filter(|_| self.is_fixed()) {
            Some(r) => (r.x, r.y),
            None => {
                let center = self
                    .pointer
                    .unwrap_or((half(self.bounds.w), half(self.bounds.h)));
                (center.0 - half(fitted.w), center.1 - half(fitted.h))
            }
        };
        self.fixed = Some(Fixed {
            size: fitted,
            locked,
        });
        self.drag = None;
        self.rect = Some(self.placed(top_left, fitted));
        fitted != size
    }

    /// 고정 크기에서 마우스가 움직였다. 위치가 정해지기 전에는 틀이 따라간다.
    pub fn hover(&mut self, point: (i32, i32)) {
        self.pointer = Some(point);
        if let Some(Fixed {
            size,
            locked: false,
        }) = self.fixed
        {
            let top_left = (point.0 - half(size.w), point.1 - half(size.h));
            self.rect = Some(self.placed(top_left, size));
        }
    }

    /// 고정 크기에서 클릭했다. 위치를 정하고, 정해진 상태면 다시 따라가게 한다.
    pub fn click(&mut self, point: (i32, i32)) {
        let Some(fixed) = &mut self.fixed else {
            return;
        };
        let was_locked = fixed.locked;
        fixed.locked = false;
        self.hover(point);
        if let Some(fixed) = &mut self.fixed {
            fixed.locked = !was_locked;
        }
    }

    /// 드래그를 시작한다. 고정 크기 방식에서는 위치를 정한 틀의 손잡이만 끌 수 있다.
    pub fn start_drag(&mut self, kind: DragKind, point: (i32, i32)) {
        if self.is_fixed() && !(self.is_locked() && matches!(kind, DragKind::Resize { .. })) {
            return;
        }
        let kind = if self.rect.is_none() {
            DragKind::New
        } else {
            kind
        };
        if kind == DragKind::New {
            self.rect = None;
        }
        self.drag = Some(Drag {
            kind,
            start: point,
            original: self.rect,
        });
    }

    /// 드래그 중 마우스가 `point`에 있다.
    pub fn drag_to(&mut self, point: (i32, i32)) {
        let Some(drag) = self.drag else {
            return;
        };
        match (drag.kind, drag.original) {
            (DragKind::New, _) => {
                let rect = span(drag.start, point);
                self.rect = (rect.w > 0 && rect.h > 0).then_some(rect);
            }
            (DragKind::Move, Some(r)) => {
                let top_left = (r.x + point.0 - drag.start.0, r.y + point.1 - drag.start.1);
                self.rect = Some(self.placed(top_left, Size { w: r.w, h: r.h }));
            }
            (
                DragKind::Resize {
                    left,
                    right,
                    top,
                    bottom,
                },
                Some(r),
            ) => {
                let (mut x1, mut y1) = (r.x, r.y);
                let (mut x2, mut y2) = (r.x + signed(r.w), r.y + signed(r.h));
                if left {
                    x1 = point.0;
                }
                if right {
                    x2 = point.0;
                }
                if top {
                    y1 = point.1;
                }
                if bottom {
                    y2 = point.1;
                }
                let rect = span((x1, y1), (x2, y2));
                // 변이 겹치면 1픽셀을 남긴다.
                let size = Size {
                    w: rect.w.max(1),
                    h: rect.h.max(1),
                };
                let rect = self.placed((rect.x, rect.y), size);
                if let Some(fixed) = &mut self.fixed {
                    fixed.size = Size {
                        w: rect.w,
                        h: rect.h,
                    };
                }
                self.rect = Some(rect);
            }
            (_, None) => {}
        }
    }

    /// 드래그를 끝낸다.
    pub fn end_drag(&mut self) {
        self.drag = None;
    }

    /// 방향키 이동(픽셀). 화면 밖으로 나가지 않는다. 고정 크기는 위치가 정해진 것으로 본다.
    pub fn nudge(&mut self, dx: i32, dy: i32) {
        let Some(r) = self.rect else {
            return;
        };
        let top_left = (r.x.saturating_add(dx), r.y.saturating_add(dy));
        self.rect = Some(self.placed(top_left, Size { w: r.w, h: r.h }));
        if let Some(fixed) = &mut self.fixed {
            fixed.locked = true;
        }
    }

    /// `size` 크기를 `top_left`에 놓되 이미지 안으로 밀어 넣는다.
    fn placed(&self, top_left: (i32, i32), size: Size) -> Rect {
        let max_x = (signed(self.bounds.w) - signed(size.w)).max(0);
        let max_y = (signed(self.bounds.h) - signed(size.h)).max(0);
        Rect {
            x: top_left.0.clamp(0, max_x),
            y: top_left.1.clamp(0, max_y),
            w: size.w,
            h: size.h,
        }
    }
}

fn signed(value: u32) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

fn half(value: u32) -> i32 {
    signed(value / 2)
}

fn span(a: (i32, i32), b: (i32, i32)) -> Rect {
    Rect {
        x: a.0.min(b.0),
        y: a.1.min(b.1),
        w: a.0.abs_diff(b.0),
        h: a.1.abs_diff(b.1),
    }
}

#[cfg(test)]
mod tests;
