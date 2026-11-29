use super::*;

const SCREEN: Size = Size { w: 200, h: 100 };

fn rect(x: i32, y: i32, w: u32, h: u32) -> Option<Rect> {
    Some(Rect { x, y, w, h })
}

fn dragged(from: (i32, i32), to: (i32, i32)) -> Selector {
    let mut s = Selector::new(SCREEN);
    s.start_drag(DragKind::New, from);
    s.drag_to(to);
    s.end_drag();
    s
}

#[test]
fn converts_by_scale_one_and_two() {
    let image = Size { w: 6016, h: 3384 };
    // 배율 2
    assert_eq!(
        view_to_image((140.0, 130.5), (3008.0, 1692.0), image),
        (280, 261)
    );
    // 배율 1
    assert_eq!(
        view_to_image((140.0, 130.0), (6016.0, 3384.0), image),
        (140, 130)
    );
    assert_eq!(
        image_to_view((1280, 720), (3008.0, 1692.0), image),
        (640.0, 360.0)
    );
}

#[test]
fn converts_fractional_scale_and_reaches_edges() {
    let image = Size { w: 2880, h: 1800 };
    let view = (1920.0, 1200.0);
    assert_eq!(view_to_image((0.0, 0.0), view, image), (0, 0));
    assert_eq!(view_to_image(view, view, image), (2880, 1800));
    assert_eq!(view_to_image((-5.0, 9999.0), view, image), (0, 1800));
    assert_eq!(view_to_image((1.0, 1.0), (0.0, 0.0), image), (0, 0));
}

#[test]
fn drag_in_any_direction_gives_same_rect() {
    assert_eq!(dragged((10, 20), (50, 60)).rect(), rect(10, 20, 40, 40));
    assert_eq!(dragged((50, 60), (10, 20)).rect(), rect(10, 20, 40, 40));
    // 클릭만 하면 선택이 없다.
    assert_eq!(dragged((10, 20), (10, 20)).rect(), None);
}

#[test]
fn nudge_moves_exact_pixels_and_stays_inside() {
    let mut s = dragged((10, 10), (50, 40));
    s.nudge(1, 0);
    s.nudge(0, -10);
    assert_eq!(s.rect(), rect(11, 0, 40, 30));
    s.nudge(10_000, 10_000);
    assert_eq!(s.rect(), rect(160, 70, 40, 30));
}

#[test]
fn move_keeps_size() {
    let mut s = dragged((10, 10), (50, 40));
    s.start_drag(DragKind::Move, (20, 20));
    s.drag_to((0, 90));
    assert_eq!(s.rect(), rect(0, 70, 40, 30));
}

#[test]
fn resize_follows_handle_and_may_cross() {
    let mut s = dragged((10, 10), (50, 40));
    s.start_drag("se".parse().unwrap(), (50, 40));
    s.drag_to((70, 60));
    assert_eq!(s.rect(), rect(10, 10, 60, 50));
    s.start_drag("w".parse().unwrap(), (10, 10));
    s.drag_to((100, 0));
    assert_eq!(s.rect(), rect(70, 10, 30, 50));
    s.start_drag("e".parse().unwrap(), (100, 10));
    s.drag_to((70, 10));
    assert_eq!(s.rect(), rect(70, 10, 1, 50));
    assert!("x".parse::<DragKind>().is_err());
}

#[test]
fn fixed_frame_follows_until_click() {
    let mut s = Selector::new(SCREEN);
    assert!(!s.use_fixed(Size { w: 40, h: 20 }));
    assert_eq!(s.rect(), rect(80, 40, 40, 20));
    s.hover((0, 0));
    assert_eq!(s.rect(), rect(0, 0, 40, 20));
    s.click((100, 50));
    assert!(s.is_locked());
    s.hover((0, 0));
    assert_eq!(s.rect(), rect(80, 40, 40, 20));
    s.nudge(1, 1);
    assert_eq!(s.rect(), rect(81, 41, 40, 20));
    s.click((0, 0));
    assert!(!s.is_locked());
    assert_eq!(s.rect(), rect(0, 0, 40, 20));
}

#[test]
fn locked_fixed_frame_can_be_resized_by_handle() {
    let mut s = Selector::new(SCREEN);
    s.use_fixed(Size { w: 40, h: 20 });
    // 마우스를 따라다니는 동안에는 끌 수 없다.
    s.start_drag("se".parse().unwrap(), (120, 60));
    s.drag_to((150, 90));
    assert_eq!(s.fixed_size(), Some(Size { w: 40, h: 20 }));
    s.click((100, 50));
    s.start_drag("se".parse().unwrap(), (120, 60));
    s.drag_to((150, 90));
    s.end_drag();
    assert_eq!(s.rect(), rect(80, 40, 70, 50));
    assert_eq!(s.fixed_size(), Some(Size { w: 70, h: 50 }));
    assert!(s.is_locked());
    s.start_drag(DragKind::New, (0, 0));
    s.drag_to((10, 10));
    assert_eq!(s.rect(), rect(80, 40, 70, 50));
}

#[test]
fn oversized_fixed_frame_is_reduced() {
    let mut s = Selector::new(SCREEN);
    assert!(s.use_fixed(Size { w: 1280, h: 50 }));
    assert_eq!(s.rect(), rect(0, 25, 200, 50));
    s.use_region();
    assert_eq!(s.rect(), None);
}

#[test]
fn locked_fixed_frame_can_be_moved_by_drag() {
    let mut s = Selector::new(SCREEN);
    s.use_fixed(Size { w: 40, h: 20 });
    s.click((100, 50));
    s.start_drag(DragKind::Move, (100, 50));
    s.drag_to((110, 55));
    s.end_drag();
    assert_eq!(s.rect(), rect(90, 45, 40, 20));
    assert!(s.is_locked());
}
