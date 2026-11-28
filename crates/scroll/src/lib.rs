//! 스크롤 캡처(F6): 같은 영역을 반복해 찍은 화면을 겹치는 부분을 찾아 이어 붙인다.
//!
//! 화면 수집과 휠 입력은 이 크레이트 밖에서 하며, 여기서는 받은 화면만 다룬다.

mod overlap;
mod run;
mod stitch;

pub use run::{Control, End, RunError, Shot, Status, run};
pub use stitch::{Options, Outcome, StitchError, Stitched, Stitcher};
