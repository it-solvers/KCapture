//! 시험 창을 띄우고 닫는 보조 함수와 색 판정.
use crate::Res;
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};

/// 실행 중인 시험 창. 버려질 때 프로세스를 끝낸다.
pub struct Panel {
    child: Child,
    /// 시스템이 부여한 창 번호.
    pub window_id: u32,
}

impl Panel {
    /// 같은 폴더의 `panel` 실행 파일로 시험 창을 띄운다.
    pub fn open(seconds: u32, sharing_none: bool) -> Res<Self> {
        let exe = std::env::current_exe()?.with_file_name("panel");
        let mut cmd = Command::new(exe);
        cmd.arg(seconds.to_string()).stdout(Stdio::piped());
        if sharing_none {
            cmd.arg("none");
        }
        let mut child = cmd.spawn()?;
        let out = child.stdout.take().ok_or("출력 연결 실패")?;
        let mut line = String::new();
        BufReader::new(out).read_line(&mut line)?;
        let window_id = line.trim().parse()?;
        Ok(Self { child, window_id })
    }
}

impl Drop for Panel {
    fn drop(&mut self) {
        // 이미 끝난 프로세스면 실패해도 문제없다.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// 시험 창 색(자홍색)으로 볼 수 있는 RGBA 픽셀인지 판정한다.
pub fn is_magenta(p: &[u8]) -> bool {
    p.len() >= 3 && p[0] > 200 && p[1] < 90 && p[2] > 200
}

/// 사각형(픽셀) 안에서 자홍색이 아닌 픽셀 수와 전체 픽셀 수를 센다.
pub fn count_other(
    rgba: &[u8],
    width: usize,
    x: usize,
    y: usize,
    w: usize,
    h: usize,
) -> (usize, usize) {
    let mut other = 0;
    let mut total = 0;
    for row in rgba.chunks_exact(width.max(1) * 4).skip(y).take(h) {
        for p in row.as_chunks::<4>().0.iter().skip(x).take(w) {
            total += 1;
            other += usize::from(!is_magenta(p));
        }
    }
    (other, total)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_non_magenta_inside_rect() {
        let m = [255, 0, 255, 255];
        let k = [0, 0, 0, 255];
        let img: Vec<u8> = [m, m, m, k, m, m].concat();
        assert_eq!(count_other(&img, 3, 0, 0, 3, 2), (1, 6));
        assert_eq!(count_other(&img, 3, 1, 0, 2, 1), (0, 2));
    }
}
