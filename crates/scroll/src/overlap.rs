//! 두 화면의 겹침 위치 찾기. 화면은 같은 크기의 BGRA 행 묶음이다.

/// 겹쳐야 하는 최소 행 수.
const MIN_OVERLAP_ROWS: usize = 16;
/// 정확히 같지 않을 때 허용하는 색 값 하나당 평균 차이(0~255).
const MAX_MEAN_DIFFERENCE: f64 = 2.0;
/// 정확히 같지 않을 때 같아야 하는 행의 최소 비율.
const MIN_EQUAL_ROW_RATIO: f64 = 0.6;
/// 평균 차이를 계산해 볼 후보 수.
const CANDIDATES: usize = 8;

/// 화면의 본문(고정 영역을 뺀 부분). 행마다 해시를 미리 계산해 둔다.
pub(crate) struct Body<'a> {
    pixels: &'a [u8],
    row_bytes: usize,
    hashes: Vec<u64>,
}

impl<'a> Body<'a> {
    /// `pixels`는 `row_bytes` 길이의 행이 이어진 데이터다.
    pub(crate) fn new(pixels: &'a [u8], row_bytes: usize) -> Self {
        let hashes = pixels.chunks_exact(row_bytes).map(hash).collect();
        Self {
            pixels,
            row_bytes,
            hashes,
        }
    }

    fn rows(&self) -> usize {
        self.hashes.len()
    }

    fn range(&self, from: usize, count: usize) -> &[u8] {
        &self.pixels[from * self.row_bytes..(from + count) * self.row_bytes]
    }
}

/// 행 하나의 해시. 비교를 빠르게 하기 위한 것이며, 정확 일치는 바이트로 다시 확인한다.
fn hash(row: &[u8]) -> u64 {
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    let (words, rest) = row.as_chunks::<8>();
    let mut value = 0xcbf2_9ce4_8422_2325_u64;
    for word in words {
        value = (value ^ u64::from_le_bytes(*word))
            .wrapping_mul(PRIME)
            .rotate_left(23);
    }
    for &byte in rest {
        value = (value ^ u64::from(byte)).wrapping_mul(PRIME);
    }
    value
}

/// 겹침이 필요한 최소 행 수.
fn min_overlap(rows: usize) -> usize {
    MIN_OVERLAP_ROWS.max(rows / 10).min(rows)
}

/// `after`가 `before`보다 몇 행 아래로 내려갔는지 찾는다. 못 찾으면 `None`.
///
/// 먼저 겹치는 부분이 완전히 같은 위치를 찾고, 없으면(커서 깜박임 등) 색 차이가 가장 작은
/// 위치를 기준값 안에서만 받아들인다. 후보가 여럿이면 `expected`에 가까운 값을 고른다.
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

    // (같은 행의 비율, 이동량)
    let mut scored: Vec<(f64, usize)> = Vec::new();
    let mut exact = Vec::new();
    for shift in 1..=last {
        let overlap = rows - shift;
        let equal = before.hashes[shift..]
            .iter()
            .zip(&after.hashes[..overlap])
            .filter(|(a, b)| a == b)
            .count();
        if equal == overlap {
            exact.push(shift);
        } else {
            scored.push((equal as f64 / overlap as f64, shift));
        }
    }
    exact.sort_by_key(|&s| preference(s));
    if let Some(shift) = exact
        .into_iter()
        .find(|&s| before.range(s, rows - s) == after.range(0, rows - s))
    {
        return Some(shift);
    }

    scored.retain(|(ratio, _)| *ratio >= MIN_EQUAL_ROW_RATIO);
    scored.sort_by(|a, b| {
        b.0.total_cmp(&a.0)
            .then_with(|| preference(a.1).cmp(&preference(b.1)))
    });
    scored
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
