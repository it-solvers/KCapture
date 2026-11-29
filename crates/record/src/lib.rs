//! 영상 녹화(F7). 화면 장면을 정해진 프레임 속도로 FFmpeg에 넘겨 MP4로 저장한다.
//!
//! 녹화하는 동안에는 도중에 끊겨도 읽을 수 있는 조각 MP4(영상)와 압축하지 않은 소리를 임시
//! 파일로 쓰고, 끝낼 때 영상은 다시 인코딩하지 않고 옮기며 소리는 AAC로 바꿔 합친다.

mod decor;
mod engine;
mod error;
mod ffmpeg;
mod pacer;
mod shapes;
mod sound;

pub use decor::{Pointer, PointerSource, RippleSize, Sprite};
pub use engine::{Options, Outcome, Overlay, Recorder, Status};
pub use error::RecordError;
pub use ffmpeg::{crf, discard, find_ffmpeg, frame_rate, recover, temp_path};
pub use shapes::shape_sprite;
pub use sound::{Lost, SoundKind, SoundReport, Sounds};
