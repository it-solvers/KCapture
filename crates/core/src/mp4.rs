//! MP4 파일에서 영상 길이만 읽는다. 캡처 목록(F12)에 보여 준다.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;
use std::time::Duration;

/// 영상 길이. 읽을 수 없거나 MP4가 아니면 `None`이다.
pub fn duration(path: &Path) -> Option<Duration> {
    let mut file = File::open(path).ok()?;
    let end = file.metadata().ok()?.len();
    read_duration(&mut file, end).ok().flatten()
}

/// 상자(box)를 건너뛰며 `moov` 안의 `mvhd`를 찾는다. 영상 데이터는 읽지 않는다.
fn read_duration(source: &mut (impl Read + Seek), mut end: u64) -> io::Result<Option<Duration>> {
    let mut at = 0;
    while at + 8 <= end {
        source.seek(SeekFrom::Start(at))?;
        let mut head = [0; 8];
        source.read_exact(&mut head)?;
        let [a, b, c, d, name @ ..] = head;
        let (size, header) = match u32::from_be_bytes([a, b, c, d]) {
            // 크기 1은 바로 뒤의 8바이트에 크기가 있다는 뜻이다.
            1 => (number(source, 8)?, 16),
            // 크기 0은 끝까지라는 뜻이다.
            0 => (end - at, 8),
            size => (u64::from(size), 8),
        };
        if size < header || size > end - at {
            return Ok(None);
        }
        match &name {
            b"moov" => {
                end = at + size;
                at += header;
            }
            b"mvhd" => {
                let version = number(source, 1)?;
                // 표시 1바이트 뒤의 3바이트와 만든 시각, 바꾼 시각을 건너뛴다.
                let width = if version == 1 { 8 } else { 4 };
                source.seek(SeekFrom::Current(3 + 2 * width))?;
                let scale = number(source, 4)?;
                let length = number(source, width.unsigned_abs() as usize)?;
                return Ok(
                    (scale > 0).then(|| Duration::from_secs_f64(length as f64 / scale as f64))
                );
            }
            _ => at += size,
        }
    }
    Ok(None)
}

/// 큰 자리부터 적힌 `bytes`바이트 숫자.
fn number(source: &mut impl Read, bytes: usize) -> io::Result<u64> {
    let mut buffer = [0; 8];
    source.read_exact(&mut buffer[8 - bytes.min(8)..])?;
    Ok(u64::from_be_bytes(buffer))
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    fn boxed(name: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let size = (body.len() as u32 + 8).to_be_bytes();
        [&size[..], name, body].concat()
    }

    fn read(data: Vec<u8>) -> Option<Duration> {
        let end = data.len() as u64;
        read_duration(&mut Cursor::new(data), end).ok().flatten()
    }

    #[test]
    fn reads_length_from_movie_header() {
        // 버전 0: 표시 4, 시각 4+4, 단위 1000, 길이 90500.
        let mut header = vec![0; 12];
        header.extend(1000u32.to_be_bytes());
        header.extend(90_500u32.to_be_bytes());
        let movie = boxed(b"moov", &boxed(b"mvhd", &header));
        let file = [boxed(b"ftyp", b"isom"), movie].concat();
        assert_eq!(read(file), Some(Duration::from_millis(90_500)));
    }

    #[test]
    fn broken_or_other_files_have_no_length() {
        assert_eq!(read(Vec::new()), None);
        assert_eq!(read(b"not a movie at all".to_vec()), None);
        assert_eq!(read(boxed(b"ftyp", b"isom")), None);
    }
}
