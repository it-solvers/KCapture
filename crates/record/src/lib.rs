//! 영상 녹화(F7). 화면 장면을 정해진 프레임 속도로 FFmpeg에 넘겨 MP4로 저장한다.
//!
//! 녹화하는 동안에는 도중에 끊겨도 읽을 수 있는 조각 MP4를 임시 파일로 쓰고,
//! 끝낼 때 다시 인코딩하지 않고 최종 MP4로 옮긴다. 소리는 M8에서 더한다.

mod decor;
mod engine;
mod error;
mod ffmpeg;
mod pacer;
mod shapes;

pub use decor::{Pointer, PointerSource, RippleSize, Sprite};
pub use engine::{Options, Outcome, Overlay, Recorder, Status};
pub use error::RecordError;
pub use ffmpeg::{crf, find_ffmpeg, recover, temp_path};
pub use shapes::shape_sprite;
