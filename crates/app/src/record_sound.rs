//! 녹화에 넣을 소리를 준비하고, 가져오지 못하거나 끊겼을 때 묻고 알린다.

use std::sync::mpsc::Receiver;

use kcapture_core::settings::VideoSettings;
use kcapture_platform::{Permission, is_granted, open_permission_settings};
use kcapture_record::{Outcome, SoundKind, Sounds};
use tauri::AppHandle;

use crate::{notify, settings_window};

/// 시작 전에 소리를 가져오지 못했을 때의 단추. 순서가 답의 번호다.
const START_BUTTONS: [&str; 3] = ["소리 없이 녹화", "K캡처 설정 열기", "취소"];
/// 권한이 없을 때는 맥의 시스템 설정을 연다.
const START_PERMISSION_BUTTONS: [&str; 3] = ["소리 없이 녹화", "시스템 설정 열기", "취소"];
/// 남은 소리가 있을 때의 단추.
const PARTIAL_BUTTONS: [&str; 3] = ["이 소리 없이 녹화", "K캡처 설정 열기", "취소"];
const PARTIAL_PERMISSION_BUTTONS: [&str; 3] = ["이 소리 없이 녹화", "시스템 설정 열기", "취소"];
/// 녹화 중에 소리가 끊겼을 때의 단추.
const LOST_BUTTONS: [&str; 2] = ["소리 없이 계속", "지금까지 저장하고 종료"];
/// 소리와 영상의 길이가 이보다 크게 다르면 알린다.
const GAP_WARNING_MS: u64 = 500;

/// 가져오지 못한 소리 하나.
struct Missing {
    kind: SoundKind,
    reason: String,
    /// 마이크 권한이 없어서였는지 여부.
    permission: bool,
}

/// 소리를 준비한 뒤 이어서 할 일.
pub enum Start {
    /// 이 소리로 녹화를 시작한다.
    Ready(Sounds),
    /// 설정을 열었으므로 영역을 남긴 채 시작 대기로 돌아간다.
    Back,
    /// 녹화를 그만둔다.
    Cancel,
}

/// 설정에서 켠 소리의 녹음을 시작한다. 가져오지 못한 소리가 있으면 어떻게 할지 묻는다.
/// 녹화 작업 스레드에서 부른다.
pub fn start(app: &AppHandle, video: &VideoSettings) -> Start {
    let mut missing = Vec::new();
    let mut sounds = Sounds::default();
    if video.system_audio {
        match kcapture_audio::system_audio() {
            Ok(source) => sounds.system = Some(source),
            Err(e) => missing.push(Missing {
                kind: SoundKind::System,
                reason: e.to_string(),
                permission: false,
            }),
        }
    }
    if video.microphone && kcapture_audio::microphone_supported() {
        if !is_granted(Permission::Microphone) {
            missing.push(Missing {
                kind: SoundKind::Microphone,
                reason: "마이크 권한이 없습니다".to_owned(),
                permission: true,
            });
        } else {
            match kcapture_audio::microphone() {
                Ok(source) => sounds.microphone = Some(source),
                Err(e) => missing.push(Missing {
                    kind: SoundKind::Microphone,
                    reason: e.to_string(),
                    permission: false,
                }),
            }
        }
    }
    let Some(first) = missing.first() else {
        return Start::Ready(sounds);
    };
    let names: Vec<&str> = missing.iter().map(|m| m.kind.name()).collect();
    let title = format!("{}를 녹음할 수 없습니다", names.join("와 "));
    let mut message = "소리 없이 녹화하거나 설정을 확인할 수 있습니다.".to_owned();
    for one in &missing {
        message.push_str(&format!("\n{}: {}", one.kind.name(), one.reason));
    }
    let remaining = if sounds.system.is_some() {
        Some(SoundKind::System)
    } else {
        sounds.microphone.is_some().then_some(SoundKind::Microphone)
    };
    if let Some(kind) = remaining {
        message.push_str(&format!("\n{}는 그대로 녹음합니다.", kind.name()));
    }
    let permission = first.permission;
    let buttons = match (remaining.is_some(), permission) {
        (true, true) => &PARTIAL_PERMISSION_BUTTONS,
        (true, false) => &PARTIAL_BUTTONS,
        (false, true) => &START_PERMISSION_BUTTONS,
        (false, false) => &START_BUTTONS,
    };
    match notify::ask(app, title, message, buttons)
        .recv()
        .ok()
        .flatten()
    {
        Some(1) => {
            open_settings(app, permission);
            Start::Back
        }
        Some(2) => Start::Cancel,
        // 물을 수 없으면 영상 녹화를 포기하지 않는다.
        _ => Start::Ready(sounds),
    }
}

fn open_settings(app: &AppHandle, permission: bool) {
    if permission {
        if let Err(e) = open_permission_settings(Permission::Microphone) {
            notify::show_message(app, "설정을 열지 못했습니다", &e.to_string());
        }
        return;
    }
    let handle = app.clone();
    // 창은 화면 조작 스레드에서 연다.
    if let Err(e) = app.run_on_main_thread(move || settings_window::open(&handle)) {
        eprintln!("설정 화면을 열지 못했습니다: {e}");
    }
}

/// 녹화 중에 `kind` 소리가 `at`(분과 초)부터 끊겼음을 알리고 어떻게 할지 묻는다. 답이 1이면
/// 지금까지를 저장하고 끝낸다.
pub fn ask_lost(app: &AppHandle, kind: SoundKind, at: &str) -> Receiver<Option<usize>> {
    let message = format!(
        "{at}부터 {}가 들어오지 않습니다. 영상은 계속 녹화 중입니다.",
        kind.name()
    );
    let title = "녹화 중 소리가 끊겼습니다".to_owned();
    notify::ask(app, title, message, &LOST_BUTTONS)
}

/// 저장한 뒤 소리에 문제가 있었으면 알린다. `told`인 끊김은 이미 알렸다.
pub fn report(app: &AppHandle, outcome: &Outcome, told: bool) {
    let mut problems: Vec<String> = outcome.sound_problem.iter().cloned().collect();
    for sound in &outcome.sounds {
        println!(
            "{}: 영상과의 끝 차이 {}ms, 중간에 채움 {}ms, 버림 {}ms",
            sound.kind.name(),
            sound.short_ms,
            sound.filled.as_millis(),
            sound.dropped.as_millis()
        );
        match &sound.lost {
            Some(reason) if !told => problems.push(format!(
                "{}가 끊겨 그 뒤는 소리 없이 저장했습니다({reason})",
                sound.kind.name()
            )),
            None if sound.short_ms.unsigned_abs() > GAP_WARNING_MS => problems.push(format!(
                "{}와 영상의 길이가 {:.1}초 다릅니다. 영상을 확인해 주세요",
                sound.kind.name(),
                sound.short_ms.unsigned_abs() as f64 / 1000.0
            )),
            _ => {}
        }
    }
    if !problems.is_empty() {
        let message = format!("{}: {}", problems.join(" / "), outcome.path.display());
        notify::show_message(app, "녹음한 소리를 확인해 주세요", &message);
    }
}
