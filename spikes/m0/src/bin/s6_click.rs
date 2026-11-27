//! 시험 6-나: 시험 창을 띄우고 왼쪽 2번, 오른쪽 1번 클릭을 합성한다.
use m0::panel::Panel;
use m0::{input, Res};
use std::time::Duration;

fn main() -> Res<()> {
    let _panel = Panel::open(8, false)?;
    std::thread::sleep(Duration::from_millis(1000));
    let at = input::warp_to_panel()?;
    for right in [false, false, true] {
        std::thread::sleep(Duration::from_millis(700));
        input::click(at, right)?;
    }
    println!("합성 클릭 3번(왼쪽 2, 오른쪽 1) 전송");
    Ok(())
}
