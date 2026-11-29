//! 저장 파일명 규칙.

/// 캡처 종류. 파일명의 `{종류}`에 들어간다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureKind {
    /// 스크린샷.
    Screenshot,
    /// 스크롤 캡처.
    Scroll,
    /// 영상 녹화.
    Recording,
}

impl CaptureKind {
    /// 파일명에 쓰는 이름.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Screenshot => "캡처",
            Self::Scroll => "스크롤",
            Self::Recording => "녹화",
        }
    }
}

/// 파일명에 넣는 현지 시각.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalTime {
    /// 연도.
    pub year: i32,
    /// 월(1~12).
    pub month: u32,
    /// 일(1~31).
    pub day: u32,
    /// 시(0~23).
    pub hour: u32,
    /// 분(0~59).
    pub minute: u32,
    /// 초(0~59).
    pub second: u32,
}

/// 규칙의 `{종류}`, `{날짜}`, `{시간}`을 바꿔 확장자 없는 파일명을 만든다.
///
/// 파일명에 쓸 수 없는 문자는 `-`로 바꾼다. 남는 이름이 없으면 종류 이름을 쓴다.
pub fn file_stem(pattern: &str, kind: CaptureKind, time: LocalTime) -> String {
    let date = format!("{:04}-{:02}-{:02}", time.year, time.month, time.day);
    let clock = format!("{:02}-{:02}-{:02}", time.hour, time.minute, time.second);
    let name: String = pattern
        .replace("{종류}", kind.label())
        .replace("{날짜}", &date)
        .replace("{시간}", &clock)
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            c if c.is_control() => '-',
            c => c,
        })
        .collect();
    // 앞의 점은 숨김 파일이 되고, 끝의 점과 공백은 Windows에서 쓸 수 없다.
    let name = name.trim_matches(|c: char| c == '.' || c.is_whitespace());
    if name.is_empty() {
        kind.label().to_owned()
    } else {
        name.to_owned()
    }
}

/// `number`번째 후보 파일명. 1은 원래 이름이다. 같은 이름이 있을 때를 위한 2번째부터는 일련번호
/// 대신 이름의 시각을 1초씩 뒤로 민다. 이름에 시각이 없거나 날짜를 넘기면 덮어쓰지 않도록
/// `_번호`를 붙인다.
pub fn candidate_file_name(stem: &str, number: u32, extension: &str) -> String {
    if number <= 1 {
        return format!("{stem}.{extension}");
    }
    match later(stem, number - 1) {
        Some(shifted) => format!("{shifted}.{extension}"),
        None => format!("{stem}_{number}.{extension}"),
    }
}

/// `stem`에서 마지막 `시-분-초`를 `seconds`초 뒤로 바꾼다.
fn later(stem: &str, seconds: u32) -> Option<String> {
    let bytes = stem.as_bytes();
    let digit = |at: usize| bytes.get(at).is_some_and(u8::is_ascii_digit);
    (0..bytes.len().checked_sub(7)?).rev().find_map(|start| {
        let part = &bytes[start..start + 8];
        let shaped = part.iter().enumerate().all(|(i, b)| match i {
            2 | 5 => *b == b'-',
            _ => b.is_ascii_digit(),
        });
        // 날짜(`2026-11-29`)의 일부를 시각으로 보지 않는다.
        if !shaped || (start > 0 && digit(start - 1)) || digit(start + 8) {
            return None;
        }
        let number = |at: usize| stem.get(start + at..start + at + 2)?.parse::<u32>().ok();
        let (hour, minute, second) = (number(0)?, number(3)?, number(6)?);
        if hour > 23 || minute > 59 || second > 59 {
            return None;
        }
        let total = hour * 3600 + minute * 60 + second + seconds;
        (total < 24 * 3600).then(|| {
            format!(
                "{}{:02}-{:02}-{:02}{}",
                &stem[..start],
                total / 3600,
                total / 60 % 60,
                total % 60,
                &stem[start + 8..]
            )
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const TIME: LocalTime = LocalTime {
        year: 2026,
        month: 11,
        day: 7,
        hour: 7,
        minute: 2,
        second: 9,
    };

    #[test]
    fn default_pattern_matches_screen_design() {
        assert_eq!(
            file_stem("{종류}_{날짜}_{시간}", CaptureKind::Screenshot, TIME),
            "캡처_2026-11-07_07-02-09"
        );
    }

    #[test]
    fn unsafe_characters_are_replaced() {
        assert_eq!(
            file_stem("../a:b?{종류}. ", CaptureKind::Scroll, TIME),
            "-a-b-스크롤"
        );
        assert_eq!(file_stem(" .. ", CaptureKind::Recording, TIME), "녹화");
    }

    #[test]
    fn duplicates_move_to_the_next_second() {
        let name = |stem, number| candidate_file_name(stem, number, "png");
        let stem = "캡처_2026-11-07_07-59-59";
        assert_eq!(name(stem, 1), "캡처_2026-11-07_07-59-59.png");
        assert_eq!(name(stem, 2), "캡처_2026-11-07_08-00-00.png");
        assert_eq!(
            name("녹화_2026-11-07_07-02-09_복구", 3),
            "녹화_2026-11-07_07-02-11_복구.png"
        );
    }

    #[test]
    fn names_without_a_time_still_never_collide() {
        assert_eq!(candidate_file_name("a", 2, "png"), "a_2.png");
        assert_eq!(
            candidate_file_name("2026-11-07", 2, "png"),
            "2026-11-07_2.png"
        );
        assert_eq!(
            candidate_file_name("a_23-59-59", 2, "png"),
            "a_23-59-59_2.png"
        );
    }
}
