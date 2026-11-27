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
            Self::Recording => "강의녹화",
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
}

/// 규칙의 `{종류}`, `{날짜}`, `{시간}`을 바꿔 확장자 없는 파일명을 만든다.
///
/// 파일명에 쓸 수 없는 문자는 `-`로 바꾼다. 남는 이름이 없으면 종류 이름을 쓴다.
pub fn file_stem(pattern: &str, kind: CaptureKind, time: LocalTime) -> String {
    let date = format!("{:04}-{:02}-{:02}", time.year, time.month, time.day);
    let clock = format!("{:02}-{:02}", time.hour, time.minute);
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

/// `number`번째 후보 파일명. 1은 원래 이름이고 2부터 `_번호`를 붙인다.
pub fn numbered_file_name(stem: &str, number: u32, extension: &str) -> String {
    if number <= 1 {
        format!("{stem}.{extension}")
    } else {
        format!("{stem}_{number}.{extension}")
    }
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
    };

    #[test]
    fn default_pattern_matches_screen_design() {
        assert_eq!(
            file_stem("{종류}_{날짜}_{시간}", CaptureKind::Screenshot, TIME),
            "캡처_2026-11-07_07-02"
        );
    }

    #[test]
    fn unsafe_characters_are_replaced() {
        assert_eq!(
            file_stem("../a:b?{종류}. ", CaptureKind::Scroll, TIME),
            "-a-b-스크롤"
        );
        assert_eq!(file_stem(" .. ", CaptureKind::Recording, TIME), "강의녹화");
    }

    #[test]
    fn duplicates_get_numbers() {
        assert_eq!(numbered_file_name("a", 1, "png"), "a.png");
        assert_eq!(numbered_file_name("a", 2, "png"), "a_2.png");
    }
}
