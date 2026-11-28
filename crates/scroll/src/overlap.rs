//! 두 화면의 겹침 위치 찾기. 화면은 같은 크기의 BGRA 행 묶음이다.
//!
//! 행을 세로 띠 여러 개로 나눠 칸마다 비교한다. 늦게 나타나는 그림, 재생 중인 영상, 움직이지
//! 않는 옆 메뉴가 있어도 나머지 칸이 맞으면 이동량을 찾는다.

/// 겹쳐야 하는 최소 행 수.
const MIN_OVERLAP_ROWS: usize = 16;
/// 한 행을 나누는 세로 띠의 수.
const STRIPS: usize = 12;
/// 이동량을 받아들이는 최소 칸 일치 비율.
const MIN_MATCH_RATIO: f64 = 0.2;
/// 제자리에서 내용만 바뀐 것으로 보는 최소 칸 일치 비율.
const MIN_IN_PLACE_RATIO: f64 = 0.4;
/// 판단에 필요한 최소 칸 수.
const MIN_CELLS: usize = 24;
/// 정확히 같지 않을 때 허용하는 색 값 하나당 평균 차이(0~255).
const MAX_MEAN_DIFFERENCE: f64 = 2.0;
/// 가장 많이 맞는 위치에 견줘 맞은 칸이 이 비율보다 적으면 근거가 부족한 것으로 본다.
const MIN_EVIDENCE_RATIO: f64 = 0.5;
/// 일부만 맞는 위치를 받아들일 때 겹쳐야 하는 부분(높이의 1/4). 좁게 겹치면 우연히 맞기 쉽다.
const TOLERANT_OVERLAP_DIVISOR: usize = 4;
/// 평균 차이를 계산해 볼 후보 수.
const CANDIDATES: usize = 8;

/// 칸 하나. 한 가지 색으로만 된 칸은 어디와도 맞으므로 비교에 쓰지 않는다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Cell {
    hash: u64,
    plain: bool,
}

/// 화면의 본문(고정 영역을 뺀 부분). 칸마다 해시를 미리 계산해 둔다.
pub(crate) struct Body<'a> {
    pixels: &'a [u8],
    row_bytes: usize,
    /// 행마다 `STRIPS`개 이하의 칸.
    cells: Vec<Cell>,
    strips: usize,
}

impl<'a> Body<'a> {
    /// `pixels`는 `row_bytes` 길이의 행이 이어진 데이터다.
    pub(crate) fn new(pixels: &'a [u8], row_bytes: usize) -> Self {
        // 칸 너비는 픽셀(4바이트) 단위로 맞춘다.
        let strip_bytes = (row_bytes / 4).div_ceil(STRIPS).max(1) * 4;
        let strips = row_bytes.div_ceil(strip_bytes);
        let cells = pixels
            .chunks_exact(row_bytes)
            .flat_map(|row| row.chunks(strip_bytes).map(cell))
            .collect();
        Self {
            pixels,
            row_bytes,
            cells,
            strips,
        }
    }

    fn rows(&self) -> usize {
        self.pixels.len() / self.row_bytes
    }

    fn row(&self, index: usize) -> &[Cell] {
        &self.cells[index * self.strips..(index + 1) * self.strips]
    }

    fn range(&self, from: usize, count: usize) -> &[u8] {
        &self.pixels[from * self.row_bytes..(from + count) * self.row_bytes]
    }
}

fn cell(bytes: &[u8]) -> Cell {
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    let (words, rest) = bytes.as_chunks::<8>();
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for word in words {
        hash = (hash ^ u64::from_le_bytes(*word))
            .wrapping_mul(PRIME)
            .rotate_left(23);
    }
    for &byte in rest {
        hash = (hash ^ u64::from(byte)).wrapping_mul(PRIME);
    }
    let first = bytes.get(..4).unwrap_or(bytes);
    let plain = bytes.chunks(4).all(|pixel| pixel == first);
    Cell { hash, plain }
}

/// 겹침이 필요한 최소 행 수.
fn min_overlap(rows: usize) -> usize {
    MIN_OVERLAP_ROWS.max(rows / 10).min(rows)
}

/// `before`를 `shift`행 올렸을 때 `after`와 맞는 칸의 (일치 수, 비교한 수).
///
/// `skip_still`이면 `after`에서 제자리 그대로인 칸은 세지 않는다. 움직이지 않는 부분이
/// 이동량 판단을 흐리지 않게 한다.
fn matches(before: &Body<'_>, after: &Body<'_>, shift: usize, skip_still: bool) -> (usize, usize) {
    let (mut equal, mut total) = (0, 0);
    for i in 0..before.rows() - shift {
        let moved = before.row(i + shift);
        let target = after.row(i);
        let still = before.row(i);
        for k in 0..before.strips {
            if moved[k].plain && target[k].plain {
                continue;
            }
            if skip_still && target[k] == still[k] {
                continue;
            }
            total += 1;
            equal += usize::from(moved[k] == target[k]);
        }
    }
    (equal, total)
}

/// 이동하지 않고 일부 내용만 바뀌었는지 여부(그림이 늦게 나타나는 경우 등).
pub(crate) fn changed_in_place(before: &Body<'_>, after: &Body<'_>) -> bool {
    if before.rows() != after.rows() {
        return false;
    }
    let (equal, total) = matches(before, after, 0, false);
    total >= MIN_CELLS && equal as f64 / total as f64 >= MIN_IN_PLACE_RATIO
}

/// `after`가 `before`보다 몇 행 아래로 내려갔는지 찾는다. 못 찾으면 `None`.
///
/// 겹치는 부분이 완전히 같은 위치를 먼저 찾고, 없으면 칸이 가장 잘 맞는 위치를 고른다.
/// 그것도 없으면(글자가 조금씩 다르게 그려지는 경우) 색 차이가 가장 작은 위치를 기준값
/// 안에서만 받아들인다. 같은 조건이면 `expected`에 가까운 값을 고른다.
pub(crate) fn find_shift(
    before: &Body<'_>,
    after: &Body<'_>,
    expected: Option<usize>,
) -> Option<usize> {
    let rows = before.rows();
    if rows != after.rows() || rows == 0 {
        return None;
    }
    let last = rows - min_overlap(rows);
    let preference = |shift: usize| (expected.map_or(shift, |e| e.abs_diff(shift)), shift);

    let mut exact: Vec<usize> = (1..=last)
        .filter(|&shift| {
            let (equal, total) = matches(before, after, shift, false);
            equal == total && before.range(shift, rows - shift) == after.range(0, rows - shift)
        })
        .collect();
    exact.sort_by_key(|&s| preference(s));
    if let Some(&shift) = exact.first() {
        return Some(shift);
    }

    // (맞은 칸 수, 일치 비율, 이동량)
    let widest = rows - (rows / TOLERANT_OVERLAP_DIVISOR).max(min_overlap(rows));
    let scored: Vec<(usize, f64, usize)> = (1..=widest)
        .filter_map(|shift| {
            let (equal, total) = matches(before, after, shift, true);
            (total >= MIN_CELLS).then(|| (equal, equal as f64 / total as f64, shift))
        })
        .collect();
    let most = scored.iter().map(|c| c.0).max().unwrap_or(0);
    let best = scored
        .into_iter()
        .filter(|&(equal, ratio, _)| {
            ratio >= MIN_MATCH_RATIO && equal as f64 >= most as f64 * MIN_EVIDENCE_RATIO
        })
        .min_by(|a, b| {
            b.1.total_cmp(&a.1)
                .then_with(|| preference(a.2).cmp(&preference(b.2)))
        });
    if let Some((_, _, shift)) = best {
        return Some(shift);
    }

    // 칸이 하나도 정확히 맞지 않는 경우를 위해 모든 위치의 일부 행을 먼저 견줘 후보를 고른다.
    let mut rough: Vec<(f64, usize)> = (1..=last)
        .map(|shift| {
            let overlap = rows - shift;
            let step = (overlap / 32).max(1);
            let sum: f64 = (0..overlap)
                .step_by(step)
                .map(|i| mean_difference(before.range(i + shift, 1), after.range(i, 1)))
                .sum();
            (sum / overlap.div_ceil(step) as f64, shift)
        })
        .collect();
    rough.sort_by(|a, b| {
        a.0.total_cmp(&b.0)
            .then_with(|| preference(a.1).cmp(&preference(b.1)))
    });
    rough
        .into_iter()
        .take(CANDIDATES)
        .map(|(_, s)| {
            let diff = mean_difference(before.range(s, rows - s), after.range(0, rows - s));
            (diff, s)
        })
        .filter(|(diff, _)| *diff <= MAX_MEAN_DIFFERENCE)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, s)| s)
}

/// 색 값 하나당 평균 절대 차이(SAD를 길이로 나눈 값).
fn mean_difference(a: &[u8], b: &[u8]) -> f64 {
    let sum: u64 = a
        .iter()
        .zip(b)
        .map(|(&x, &y)| u64::from(x.abs_diff(y)))
        .sum();
    sum as f64 / a.len().max(1) as f64
}
