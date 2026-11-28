//! 설정에 따라 녹화에 넣을 소리를 준비한다.

use kcapture_core::settings::VideoSettings;
use kcapture_platform::{Permission, is_granted};
use kcapture_record::Sounds;
use tauri::AppHandle;

use crate::notify;

/// 설정에서 켠 소리의 녹음을 시작한다. 가져오지 못하는 소리가 있어도 영상 녹화는 포기하지 않고,
/// 이유를 알린 뒤 그 소리 없이 돌려준다.
pub fn start(app: &AppHandle, video: &VideoSettings) -> Sounds {
    let mut problems = Vec::new();
    let system = video
        .system_audio
        .then(kcapture_audio::system_audio)
        .and_then(|made| {
            made.map_err(|e| problems.push(format!("컴퓨터 소리: {e}")))
                .ok()
        });
    let microphone = if !video.microphone || !kcapture_audio::microphone_supported() {
        None
    } else if is_granted(Permission::Microphone) {
        kcapture_audio::microphone()
            .map_err(|e| problems.push(format!("마이크: {e}")))
            .ok()
    } else {
        problems.push(
            "마이크: 권한이 없습니다. 설정 > 영상에서 \"마이크 녹음\"을 다시 켜 허용해 주세요"
                .to_owned(),
        );
        None
    };
    if !problems.is_empty() {
        let message = format!("{}. 이 소리 없이 녹화합니다.", problems.join(" / "));
        notify::show_message(app, "소리를 녹음하지 못합니다", &message);
    }
    Sounds { system, microphone }
}
