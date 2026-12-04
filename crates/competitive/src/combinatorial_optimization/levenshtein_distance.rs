use std::{collections::HashMap, hash::Hash};

/// Returns the edit distance with unit insertion, deletion, and substitution costs.
/// Uses O(m + n + n ceil(m / 64)) expected time and O(m + n) space, where m <= n.
pub fn levenshtein_distance<T>(x: &[T], y: &[T]) -> usize
where
    T: Eq + Hash,
{
    let (x, y) = if x.len() <= y.len() { (x, y) } else { (y, x) };
    if x.is_empty() {
        return y.len();
    }
    let prefix = levenshtein_common_prefix(x, y);
    let (x, y) = (&x[prefix..], &y[prefix..]);
    if x.is_empty() {
        return y.len();
    }
    let suffix = if x.last() == y.last() {
        let blocks = x
            .rchunks_exact(32)
            .zip(y.rchunks_exact(32))
            .take_while(|(a, b)| a == b)
            .count();
        let suffix = blocks * 32;
        suffix
            + x[..x.len() - suffix]
                .iter()
                .rev()
                .zip(y[..y.len() - suffix].iter().rev())
                .take_while(|(a, b)| a == b)
                .count()
    } else {
        0
    };
    let (x, y) = (&x[..x.len() - suffix], &y[..y.len() - suffix]);
    if x.is_empty() {
        return y.len();
    }
    let work = y.len().saturating_mul(x.len().div_ceil(64));
    if work >= 65_536
        && let Some(distance) = levenshtein_wavefront(x, y, (work / 64).clamp(2048, 1 << 22))
    {
        return distance;
    }
    levenshtein_distance_impl(x.iter(), y.iter(), Simd::detect(), |_| {})
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LevenshteinEdit {
    Match,
    Substitute,
    Insert,
    Delete,
}

/// Returns the unit-cost distance and one optimal edit sequence from `x` to `y`.
/// Edits run left to right: `Insert` consumes one element of `y`, `Delete` of `x`,
/// and `Match`/`Substitute` of each.
pub fn levenshtein_distance_with_edits<T>(x: &[T], y: &[T]) -> (usize, Vec<LevenshteinEdit>)
where
    T: Eq + Hash,
{
    let mut edits = Vec::with_capacity(x.len().max(y.len()));
    let prefix = levenshtein_common_prefix(x, y);
    edits.extend(std::iter::repeat_n(LevenshteinEdit::Match, prefix));
    let distance = levenshtein_edits(
        &x[prefix..],
        &y[prefix..],
        false,
        Simd::detect(),
        &mut edits,
    );
    (distance, edits)
}

fn levenshtein_common_prefix<T>(x: &[T], y: &[T]) -> usize
where
    T: Eq,
{
    if x.first() != y.first() {
        return 0;
    }
    let blocks = x
        .as_chunks::<32>()
        .0
        .iter()
        .zip(y.as_chunks().0)
        .take_while(|(a, b)| a == b)
        .count();
    let prefix = blocks * 32;
    prefix
        + x[prefix..]
            .iter()
            .zip(&y[prefix..])
            .take_while(|(a, b)| a == b)
            .count()
}

fn levenshtein_wavefront<T>(x: &[T], y: &[T], mut budget: usize) -> Option<usize>
where
    T: Eq,
{
    let limit = budget.isqrt().min(x.len().max(y.len()));
    if x.len().abs_diff(y.len()) > limit {
        return None;
    }
    let first = levenshtein_common_prefix(x, y);
    if first == x.len() && first == y.len() {
        return Some(0);
    }
    budget = budget.checked_sub(1 + first / 32)?;
    let base = limit + 1;
    let mut previous = vec![-1isize; 2 * limit + 3];
    let mut current = previous.clone();
    previous[base] = first as isize;
    for distance in 1..=limit {
        for diagonal in -(distance.min(y.len()) as isize)..=distance.min(x.len()) as isize {
            budget = budget.checked_sub(1)?;
            let index = (base as isize + diagonal) as usize;
            let delete = previous[index - 1];
            let substitute = previous[index];
            let insert = previous[index + 1];
            let mut position = -1;
            if delete >= 0 && delete < x.len() as isize {
                position = delete + 1;
            }
            if substitute >= 0
                && substitute < x.len() as isize
                && substitute - diagonal < y.len() as isize
            {
                position = position.max(substitute + 1);
            }
            if insert >= 0 && insert - (diagonal + 1) < y.len() as isize {
                position = position.max(insert);
            }
            if position >= 0 {
                let matched = levenshtein_common_prefix(
                    &x[position as usize..],
                    &y[(position - diagonal) as usize..],
                );
                position += matched as isize;
                if position == x.len() as isize && position - diagonal == y.len() as isize {
                    return Some(distance);
                }
                // One match run can exceed the budget, adding at most linear work.
                budget = budget.checked_sub(1 + matched / 32)?;
            }
            current[index] = position;
        }
        std::mem::swap(&mut previous, &mut current);
    }
    None
}

fn levenshtein_edits<T>(
    x: &[T],
    y: &[T],
    flipped: bool,
    simd: Simd,
    edits: &mut Vec<LevenshteinEdit>,
) -> usize
where
    T: Eq + Hash,
{
    if x.len() > y.len() {
        return levenshtein_edits(y, x, !flipped, simd, edits);
    }
    if x.len() <= 1 {
        let insert = if flipped {
            LevenshteinEdit::Delete
        } else {
            LevenshteinEdit::Insert
        };
        if x.is_empty() {
            edits.extend(std::iter::repeat_n(insert, y.len()));
            return y.len();
        }
        let position = y.iter().position(|value| value == &x[0]);
        let index = position.unwrap_or(0);
        edits.extend(std::iter::repeat_n(insert, index));
        edits.push(if position.is_some() {
            LevenshteinEdit::Match
        } else {
            LevenshteinEdit::Substitute
        });
        edits.extend(std::iter::repeat_n(insert, y.len() - index - 1));
        return y.len() - usize::from(position.is_some());
    }
    let middle = x.len() / 2;
    let mut forward = Vec::with_capacity(y.len() + 1);
    forward.push(middle);
    levenshtein_distance_impl(x[..middle].iter(), y.iter(), simd, |score| {
        forward.push(score)
    });
    let mut split = y.len();
    let mut distance = forward[split] + x.len() - middle;
    let mut index = y.len();
    // Reversed prefix scores are suffix scores in the original coordinates.
    levenshtein_distance_impl(x[middle..].iter().rev(), y.iter().rev(), simd, |score| {
        index -= 1;
        let candidate = forward[index] + score;
        if candidate < distance {
            distance = candidate;
            split = index;
        }
    });
    drop(forward);
    levenshtein_edits(&x[..middle], &y[..split], flipped, simd, edits);
    levenshtein_edits(&x[middle..], &y[split..], flipped, simd, edits);
    distance
}

#[derive(Clone, Copy)]
enum Simd {
    Scalar,
    #[cfg(target_arch = "x86_64")]
    Avx2,
    #[cfg(target_arch = "x86_64")]
    Avx512,
}

impl Simd {
    fn detect() -> Self {
        #[cfg(target_arch = "x86_64")]
        if is_x86_feature_detected!("avx2") {
            return if is_x86_feature_detected!("avx512f") {
                Self::Avx512
            } else {
                Self::Avx2
            };
        }
        Self::Scalar
    }

    fn lanes(self) -> usize {
        match self {
            Self::Scalar => 1,
            #[cfg(target_arch = "x86_64")]
            Self::Avx2 => 4,
            #[cfg(target_arch = "x86_64")]
            Self::Avx512 => 8,
        }
    }
}

fn levenshtein_distance_impl<I, F>(x: I, y: I, simd: Simd, mut row: F) -> usize
where
    I: ExactSizeIterator,
    I::Item: Eq + Hash,
    F: FnMut(usize),
{
    let m = x.len();
    if (1..=64).contains(&m) {
        let mut masks = HashMap::new();
        for (i, value) in x.enumerate() {
            *masks.entry(value).or_insert(0) |= 1 << i;
        }
        let (mut pv, mut mv) = (u64::MAX, 0);
        let mut distance = m;
        for value in y {
            let eq = masks.get(&value).copied().unwrap_or(0);
            let h = advance_word(&mut pv, &mut mv, eq, 1, m - 1);
            distance = distance.wrapping_add_signed(isize::from(h));
            row(distance);
        }
        return distance;
    }
    levenshtein_distance_blocks(x, y, simd, row)
}

fn levenshtein_distance_blocks<I, F>(x: I, y: I, simd: Simd, mut row: F) -> usize
where
    I: ExactSizeIterator,
    I::Item: Eq + Hash,
    F: FnMut(usize),
{
    let lanes = simd.lanes();
    let m = x.len();
    let n = y.len();
    let mut ids = HashMap::new();
    let mut pattern: Vec<_> = x
        .map(|value| {
            let id = ids.len();
            *ids.entry(value).or_insert(id)
        })
        .collect();
    let absent = ids.len();
    let mut y = y;
    let Some(first) = y.find_map(|value| ids.get(&value).copied()) else {
        for len in 1..=n {
            row(m.max(len));
        }
        return m.max(n);
    };
    let first_column = n - y.len() - 1;
    let mut offsets = vec![usize::MAX; absent + 1];
    // Padding covers the staggered lanes on both sides of the text.
    let mut text = vec![absent; n + 14];
    let first_column = first_column + 7;
    text[first_column] = first;
    offsets[first] = 0;
    for (id, value) in text[first_column + 1..n + 7].iter_mut().zip(y) {
        *id = ids.get(&value).copied().unwrap_or(absent);
        offsets[*id] = 0;
    }
    drop(ids);
    let shared = offsets[..absent]
        .iter()
        .filter(|&&offset| offset == 0)
        .count();
    // Bound dense mask storage by O(m + n), even for a large alphabet.
    let stride = (m.saturating_add(n) / (shared + 4)).max(lanes) / lanes * lanes;
    let stride = stride.min(m.div_ceil(64).next_multiple_of(lanes));
    let dense = lanes > 1 && stride >= 32;
    let stride = if dense { stride } else { lanes };
    let pattern_only = (shared + 1) * stride;
    let mut mask_len = 0;
    for offset in &mut offsets[..absent] {
        if *offset == 0 {
            *offset = mask_len;
            mask_len += stride;
        } else {
            *offset = pattern_only;
        }
    }
    offsets[absent] = mask_len;
    for id in pattern.iter_mut().chain(&mut text) {
        *id = offsets[*id];
    }
    drop(offsets);

    let mut horizontal = vec![0; n + 14];
    horizontal[7..n + 7].fill(1);
    let mut storage = vec![0u64; mask_len + if dense { 4 * stride } else { 2 * stride }];
    let (masks, states) = storage.split_at_mut(mask_len + 2 * stride);
    let start = 0;
    #[cfg(not(target_arch = "x86_64"))]
    let _ = states;
    #[cfg(target_arch = "x86_64")]
    let start = match simd {
        Simd::Scalar => start,
        _ if dense => {
            let (positive, negative) = states[..2 * stride].split_at_mut(stride);
            let text = &text[7..n + 7];
            let horizontal = &mut horizontal[7..n + 7];
            // SAFETY: detection checked the selected ISA.
            unsafe {
                if matches!(simd, Simd::Avx512) {
                    advance_dense_avx512(&pattern, text, horizontal, masks, positive, negative);
                } else {
                    advance_dense_avx2(&pattern, text, horizontal, masks, positive, negative);
                }
            }
            pattern.len()
        }
        _ => {
            let wide_end = if matches!(simd, Simd::Avx512) {
                pattern.len() / 512 * 512
            } else {
                0
            };
            if wide_end != 0 {
                // SAFETY: detection checked AVX-512F. Each text offset addresses
                // eight words, and text has seven padding entries on each side.
                unsafe { advance_avx512(&pattern[..wide_end], &text, &mut horizontal, masks) };
            }
            let end = pattern.len() / 256 * 256;
            if wide_end != end {
                // SAFETY: detection checked AVX2.
                unsafe { advance_avx2(&pattern[wide_end..end], &text, &mut horizontal, masks) };
            }
            end
        }
    };

    for block in pattern[start..].chunks(64) {
        for (i, &id) in block.iter().enumerate() {
            masks[id] |= 1 << i;
        }
        let shift = block.len() - 1;
        let (mut pv, mut mv) = (u64::MAX, 0);
        for (&id, h) in text[7..n + 7].iter().zip(&mut horizontal[7..n + 7]) {
            *h = advance_word(&mut pv, &mut mv, masks[id], *h, shift);
        }
        for &id in block {
            masks[id] = 0;
        }
    }
    let mut distance = m;
    for &h in &horizontal[7..n + 7] {
        distance = distance.wrapping_add_signed(isize::from(h));
        row(distance);
    }
    distance
}

#[inline]
fn advance_word(pv: &mut u64, mv: &mut u64, eq: u64, h: i8, shift: usize) -> i8 {
    let neg = u64::from(h < 0);
    let pos = u64::from(h > 0);
    let xv = eq | *mv;
    let eq = eq | neg;
    let xh = ((eq & *pv).wrapping_add(*pv) ^ *pv) | eq;
    let ph = *mv | !(xh | *pv);
    let mh = *pv & xh;
    let out = ((ph >> shift) & 1) as i8 - ((mh >> shift) & 1) as i8;
    let ph = (ph << 1) | pos;
    let mh = (mh << 1) | neg;
    *pv = mh | !(xv | ph);
    *mv = ph & xv;
    out
}

#[cfg(target_arch = "x86_64")]
macro_rules! advance_staggered {
    ($(#[$doc:meta])* [$($safety:tt)*] $name:ident, $feature:literal, $lanes:literal,
     $splat:expr, $zero:expr, $insert:expr, $rotate:expr, $matches:expr, $add:expr, $or:expr, $xor:expr, $and:expr, $shr:expr, $last:expr, $sub:expr, $shl:expr $(,)?) => {
        $(#[$doc])*
        #[target_feature(enable = $feature)]
        #[inline]
        $($safety)* fn $name(
            pattern: &[usize],
            text: &[usize],
            horizontal: &mut [i8],
            masks: &mut [u64],
        ) {
            let n = text.len() - 14;
            let all = $splat(-1);
            for group in pattern.as_chunks::<{ 64 * $lanes }>().0 {
                for (i, &id) in group.iter().enumerate() {
                    masks[id + i / 64] |= 1 << (i % 64);
                }
                let mut pv = all;
                let mut mv = $zero();
                let mut hp = $zero();
                let mut hm = $zero();
                for t in 0..n + $lanes - 1 {
                    let incoming = horizontal[t + 7];
                    let pos = $insert($rotate(hp), $splat(i64::from(incoming > 0)));
                    let neg = $insert($rotate(hm), $splat(i64::from(incoming < 0)));
                    let eq = $matches(masks, text, t);
                    let xv = $or(eq, mv);
                    let eq = $or(eq, neg);
                    let xh = $or($xor($add($and(eq, pv), pv), pv), eq);
                    let ph = $or(mv, $xor($or(xh, pv), all));
                    let mh = $and(pv, xh);
                    hp = $shr(ph);
                    hm = $shr(mh);
                    horizontal[t + 8 - $lanes] = $last($sub(hp, hm)) as i8;
                    let ph = $or($shl(ph), pos);
                    let mh = $or($shl(mh), neg);
                    pv = $or(mh, $xor($or(xv, ph), all));
                    mv = $and(ph, xv);
                }
                for (i, &id) in group.iter().enumerate() {
                    masks[id + i / 64] = 0;
                }
            }
        }
    };
}

#[cfg(target_arch = "x86_64")]
use std::arch::x86_64::*;

#[cfg(target_arch = "x86_64")]
advance_staggered!(
    [] advance_avx2,
    "avx2",
    4,
    _mm256_set1_epi64x,
    _mm256_setzero_si256,
    _mm256_blend_epi32::<3>,
    _mm256_permute4x64_epi64::<0x93>,
    |masks: &[u64], text: &[usize], t| {
        let words: [u64; 4] = std::array::from_fn(|lane| masks[text[t + 7 - lane] + lane]);
        // SAFETY: the array and the vector have the same size, and all bits are valid.
        unsafe { std::mem::transmute::<[u64; 4], __m256i>(words) }
    },
    _mm256_add_epi64,
    _mm256_or_si256,
    _mm256_xor_si256,
    _mm256_and_si256,
    _mm256_srli_epi64::<63>,
    _mm256_extract_epi64::<3>,
    _mm256_sub_epi64,
    _mm256_slli_epi64::<1>,
);

#[cfg(target_arch = "x86_64")]
advance_staggered!(
    /// # Safety
    /// Text must have seven padding entries on each side. Every text
    /// offset must address at least eight words in the mask table.
    [unsafe] advance_avx512,
    "avx512f",
    8,
    _mm512_set1_epi64,
    _mm512_setzero_si512,
    |v, low| _mm512_mask_mov_epi64(v, 1, low),
    |v| _mm512_permutexvar_epi64(_mm512_set_epi64(6, 5, 4, 3, 2, 1, 0, 7), v),
    |masks: &[u64], text: &[usize], t| {
        let reverse = _mm512_set_epi64(0, 1, 2, 3, 4, 5, 6, 7);
        let lanes = _mm512_set_epi64(7, 6, 5, 4, 3, 2, 1, 0);
        // SAFETY: the text window and every gathered mask fit the padded storage.
        unsafe {
            let ids = _mm512_loadu_si512(text.as_ptr().add(t).cast());
            let indices = _mm512_add_epi64(_mm512_permutexvar_epi64(reverse, ids), lanes);
            _mm512_i64gather_epi64::<8>(indices, masks.as_ptr().cast())
        }
    },
    _mm512_add_epi64,
    _mm512_or_si512,
    _mm512_xor_si512,
    _mm512_and_si512,
    _mm512_srli_epi64::<63>,
    |v| _mm_cvtsi128_si64(_mm_srli_si128::<8>(_mm512_extracti32x4_epi32::<3>(v))),
    _mm512_sub_epi64,
    _mm512_slli_epi64::<1>,
);

#[cfg(target_arch = "x86_64")]
macro_rules! advance_dense {
    ($name:ident, $feature:literal, $lanes:literal,
     $splat:expr, $load:expr, $and:expr, $add:expr, $andnot:expr, $signs:expr, $or:expr, $equal_max:expr, $increment:expr, $xor_or:expr, $or_not:expr, $shift_words:expr, $shl:expr, $shr:expr, $store:expr, $contains:expr $(,)?) => {
        #[target_feature(enable = $feature)]
        #[inline]
        fn $name(
            pattern: &[usize],
            text: &[usize],
            horizontal: &mut [i8],
            masks: &mut [u64],
            positive: &mut [u64],
            negative: &mut [u64],
        ) {
            let stride = positive.len();

            for group in pattern.chunks(stride * 64) {
                for (i, &offset) in group.iter().enumerate() {
                    masks[offset + i / 64] |= 1 << (i % 64);
                }
                let words = group.len().div_ceil(64).next_multiple_of($lanes);
                let positive = &mut positive[..words];
                let negative = &mut negative[..words];
                positive.fill(u64::MAX);
                negative.fill(0);
                let mut top = [0u64; $lanes];
                top[((group.len() - 1) / 64) % $lanes] = 1 << ((group.len() - 1) % 64);
                // SAFETY: top contains one complete vector.
                let top = unsafe { $load(top.as_ptr().cast()) };
                for (&offset, h) in text.iter().zip(horizontal.iter_mut()) {
                    let mut carry = u32::from(*h < 0);
                    let mut ph = $splat(i64::from(*h > 0) << 63);
                    let mut mh = $splat(i64::from(*h < 0) << 63);
                    for ((p, m), mask) in positive
                        .as_chunks_mut::<$lanes>()
                        .0
                        .iter_mut()
                        .zip(negative.as_chunks_mut::<$lanes>().0.iter_mut())
                        .zip(masks[offset..offset + words].as_chunks::<$lanes>().0)
                    {
                        // SAFETY: each chunk contains one complete vector.
                        let (eq, pv, mv) = unsafe {
                            (
                                $load(mask.as_ptr().cast()),
                                $load(p.as_ptr().cast()),
                                $load(m.as_ptr().cast()),
                            )
                        };
                        let x = $and(eq, pv);
                        let sum = $add(x, pv);
                        let generate = $signs($or(x, $andnot(sum, pv)));
                        let propagate = $equal_max(sum);
                        // Carry-in bits occupy the low lanes; the next bit is carry-out.
                        let incoming = (propagate + (generate << 1) + carry) ^ propagate;
                        carry = incoming >> $lanes;
                        let sum = $increment(sum, incoming);
                        let xv = $or(eq, mv);
                        let xh = $xor_or(sum, pv, eq);
                        let next_ph = $or_not(mv, xh, pv);
                        let next_mh = $and(pv, xh);
                        let in_p = $shift_words(next_ph, ph);
                        let in_m = $shift_words(next_mh, mh);
                        ph = next_ph;
                        mh = next_mh;
                        let shifted_ph = $or($shl(ph), $shr(in_p));
                        let shifted_mh = $or($shl(mh), $shr(in_m));
                        let pv = $or_not(shifted_mh, xv, shifted_ph);
                        let mv = $and(shifted_ph, xv);
                        // SAFETY: the chunks hold one complete vector each and are disjoint.
                        unsafe {
                            $store(p.as_mut_ptr().cast(), pv);
                            $store(m.as_mut_ptr().cast(), mv);
                        }
                    }
                    *h = $contains(ph, top) - $contains(mh, top);
                }
                for (i, &offset) in group.iter().enumerate() {
                    masks[offset + i / 64] = 0;
                }
            }
        }
    };
}

#[cfg(target_arch = "x86_64")]
advance_dense!(
    advance_dense_avx2,
    "avx2",
    4,
    _mm256_set1_epi64x,
    _mm256_loadu_si256,
    _mm256_and_si256,
    _mm256_add_epi64,
    _mm256_andnot_si256,
    |v| _mm256_movemask_pd(_mm256_castsi256_pd(v)) as u32,
    _mm256_or_si256,
    |v| _mm256_movemask_pd(_mm256_castsi256_pd(_mm256_cmpeq_epi64(
        v,
        _mm256_set1_epi64x(-1)
    ))) as u32,
    |v, incoming| {
        let positions = _mm256_set_epi64x(3, 2, 1, 0);
        let bits = _mm256_srlv_epi64(_mm256_set1_epi64x(i64::from(incoming)), positions);
        _mm256_add_epi64(v, _mm256_and_si256(bits, _mm256_set1_epi64x(1)))
    },
    |sum, pv, eq| _mm256_or_si256(_mm256_xor_si256(sum, pv), eq),
    |p, q, r| _mm256_or_si256(
        p,
        _mm256_andnot_si256(_mm256_or_si256(q, r), _mm256_set1_epi64x(-1))
    ),
    |next, previous| _mm256_blend_epi32::<3>(
        _mm256_permute4x64_epi64::<0x90>(next),
        _mm256_permute4x64_epi64::<0xff>(previous),
    ),
    _mm256_slli_epi64::<1>,
    _mm256_srli_epi64::<63>,
    _mm256_storeu_si256,
    |v, top| i8::from(_mm256_testz_si256(v, top) == 0),
);

#[cfg(target_arch = "x86_64")]
advance_dense!(
    advance_dense_avx512,
    "avx512f",
    8,
    _mm512_set1_epi64,
    _mm512_loadu_si512,
    _mm512_and_si512,
    _mm512_add_epi64,
    _mm512_andnot_si512,
    |v| _mm512_cmp_epi64_mask::<_MM_CMPINT_LT>(v, _mm512_setzero_si512()) as u32,
    _mm512_or_si512,
    |v| _mm512_cmpeq_epi64_mask(v, _mm512_set1_epi64(-1)) as u32,
    |v, incoming| _mm512_mask_add_epi64(v, incoming as u8, v, _mm512_set1_epi64(1)),
    _mm512_ternarylogic_epi64::<0xbe>,
    _mm512_ternarylogic_epi64::<0xf1>,
    _mm512_alignr_epi64::<7>,
    _mm512_slli_epi64::<1>,
    _mm512_srli_epi64::<63>,
    _mm512_storeu_si512,
    |v, top| i8::from(_mm512_test_epi64_mask(v, top) != 0),
);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::{Xorshift, testutil::exhaustive_sequences};

    fn naive_distances<T>(x: &[T], y: &[T]) -> Vec<usize>
    where
        T: Eq,
    {
        let mut dp: Vec<_> = (0..=x.len()).collect();
        let mut scores = vec![x.len()];
        for (j, b) in y.iter().enumerate() {
            let mut diagonal = dp[0];
            dp[0] = j + 1;
            for (i, a) in x.iter().enumerate() {
                let old = dp[i + 1];
                dp[i + 1] = (old.min(dp[i]) + 1).min(diagonal + usize::from(a != b));
                diagonal = old;
            }
            scores.push(dp[x.len()]);
        }
        scores
    }

    fn check<T>(x: &[T], y: &[T])
    where
        T: Eq + Hash,
    {
        let (x, y) = if x.len() <= y.len() { (x, y) } else { (y, x) };
        let scores = naive_distances(x, y);
        let expected = scores[y.len()];
        assert_eq!(levenshtein_distance(x, y), expected);
        assert_eq!(levenshtein_distance(y, x), expected);
        if x.is_empty() {
            return;
        }
        let paths = [
            Some(Simd::Scalar),
            #[cfg(target_arch = "x86_64")]
            is_x86_feature_detected!("avx2").then_some(Simd::Avx2),
            #[cfg(target_arch = "x86_64")]
            (is_x86_feature_detected!("avx2") && is_x86_feature_detected!("avx512f"))
                .then_some(Simd::Avx512),
        ];
        for simd in paths.into_iter().flatten() {
            let mut row = vec![x.len()];
            assert_eq!(
                levenshtein_distance_impl(x.iter(), y.iter(), simd, |score| row.push(score)),
                expected
            );
            assert_eq!(row, scores);
        }
    }

    fn check_edits<T>(x: &[T], y: &[T])
    where
        T: Eq + Hash,
    {
        let expected = naive_distances(x, y)[y.len()];
        for (x, y) in [(x, y), (y, x)] {
            let (distance, edits) = levenshtein_distance_with_edits(x, y);
            assert_eq!(distance, expected);
            let (mut i, mut j, mut cost) = (0, 0, 0);
            let mut restored = Vec::new();
            for edit in edits {
                cost += usize::from(edit != LevenshteinEdit::Match);
                match edit {
                    LevenshteinEdit::Match => {
                        assert!(x[i] == y[j]);
                        restored.push(&x[i]);
                        i += 1;
                        j += 1;
                    }
                    LevenshteinEdit::Substitute => {
                        assert!(x[i] != y[j]);
                        restored.push(&y[j]);
                        i += 1;
                        j += 1;
                    }
                    LevenshteinEdit::Insert => {
                        restored.push(&y[j]);
                        j += 1;
                    }
                    LevenshteinEdit::Delete => {
                        assert!(i < x.len());
                        i += 1;
                    }
                }
            }
            assert_eq!((i, j, cost), (x.len(), y.len(), distance));
            assert!(restored.into_iter().eq(y));
        }
    }

    #[test]
    fn test_levenshtein_distance() {
        let sequences: Vec<_> = exhaustive_sequences(0u8..2, 0..=6).collect();
        for x in &sequences {
            for y in &sequences {
                check(x, y);
            }
        }
        let mut rng = Xorshift::default();
        for m in [0, 1, 2].into_iter().chain(
            [1, 2, 4, 8, 12, 16]
                .into_iter()
                .flat_map(|blocks| blocks * 64 - 1..=blocks * 64 + 1),
        ) {
            for n in [m, m + 1, 2 * m + 3] {
                for alphabet in [2, 26, 100_000] {
                    let x: Vec<u32> = (0..m).map(|_| rng.random(0..alphabet)).collect();
                    let y: Vec<u32> = (0..n).map(|_| rng.random(0..alphabet)).collect();
                    check(&x, &y);
                }
            }
            let x: Vec<u32> = (0..m).map(|i| (i % 2) as u32).collect();
            check(&x, &x);
            check(&vec![0u32; m], &vec![1u32; m]);
            let mut y = x.clone();
            y.insert(0, u32::MAX);
            check(&x, &y);
            for i in [0, m / 2, m.saturating_sub(1)] {
                if let Some(value) = y.get_mut(i) {
                    *value = u32::MAX;
                }
            }
            check(&x, &y);
        }
        #[derive(PartialEq, Eq, Hash)]
        struct Token(u32);
        let x: Vec<_> = (0..513).map(Token).collect();
        let y: Vec<_> = (100..700).map(Token).collect();
        check(&x, &y);
        for m in [1, 63, 64, 65, 255, 256, 257] {
            let x: Vec<_> = (0..m).map(|i| (i % 7) as u32).collect();
            for leading in [0, 1, 63, 64, 65, 256, 513] {
                let y: Vec<_> = std::iter::repeat_n(u32::MAX, leading)
                    .chain(x.iter().copied())
                    .collect();
                check(&x, &y);
            }
        }
        // Dense masks span multiple vectors and tiles, with a partial final tile.
        let x: Vec<u32> = (0..4097).map(|i| i % 128).collect();
        let y: Vec<u32> = (0..4104).map(|_| rng.random(0..128)).collect();
        check(&x, &y);
        // Shared large alphabets exercise the small-tile gather path.
        for n in [511, 512, 513, 1023, 1024, 1025] {
            let x: Vec<u32> = (0..n).collect();
            let mut y = x.clone();
            y.rotate_left(n as usize / 3);
            check(&x, &y);
            y.reverse();
            check(&x, &y);
        }
    }

    #[test]
    fn test_levenshtein_wavefront() {
        let sequences: Vec<_> = exhaustive_sequences(0u8..2, 0..=5).collect();
        for x in &sequences {
            for y in &sequences {
                let expected = naive_distances(x, y)[y.len()];
                assert_eq!(levenshtein_wavefront(x, y, usize::MAX), Some(expected));
                for budget in [0, 1, 2, 7, 31, 128] {
                    if let Some(actual) = levenshtein_wavefront(x, y, budget) {
                        assert_eq!(actual, expected);
                    }
                }
            }
        }
        let mut rng = Xorshift::default();
        // Match blocks and the public search threshold both have boundary cases.
        for n in [31, 32, 33, 2047, 2048, 2049] {
            let x: Vec<u8> = (0..n).map(|_| rng.random(0..26)).collect();
            let mut y = x.clone();
            y[0] = 26;
            y[n - 1] = 26;
            y.insert(n / 3, 26);
            y.remove(2 * n / 3);
            let expected = naive_distances(&x, &y)[n];
            for (x, y) in [(&x, &y), (&y, &x)] {
                assert_eq!(levenshtein_wavefront(x, y, 4096), Some(expected));
                assert_eq!(levenshtein_wavefront(x, y, 1), None);
                assert_eq!(levenshtein_distance(x, y), expected);
            }
            let y: Vec<u8> = (0..n).map(|_| rng.random(0..26)).collect();
            let expected = naive_distances(&x, &y)[n];
            assert_eq!(levenshtein_wavefront(&x, &y, 64), None);
            assert_eq!(levenshtein_distance(&x, &y), expected);
        }
        // A long equal run must also spend the search budget.
        let x = vec![0u8; 4096];
        let mut y = x.clone();
        y[0] = 1;
        y[4095] = 1;
        assert_eq!(levenshtein_wavefront(&x, &y, 64), None);
        assert_eq!(levenshtein_wavefront(&x, &y, 4096), Some(2));
        assert_eq!(levenshtein_distance(&x, &y), 2);
        let x: Vec<u8> = (0..2048).map(|_| rng.random(0..26)).collect();
        for clustered in [false, true] {
            let mut y = x.clone();
            for i in 0..40 {
                let index = if clustered && i < 39 {
                    i
                } else {
                    i * 2047 / 39
                };
                y[index] = (y[index] + 1) % 26;
            }
            let expected = naive_distances(&x, &y)[y.len()];
            assert_eq!(levenshtein_wavefront(&x, &y, 4096), Some(expected));
            assert_eq!(levenshtein_distance(&x, &y), expected);
        }
        for n in [31, 32, 33, 4096] {
            let mut x = vec![0u8; n];
            x.extend([1, 2, 3]);
            x.extend(std::iter::repeat_n(0, n));
            let mut y = vec![0u8; n];
            y.extend([4, 5]);
            y.extend(std::iter::repeat_n(0, n));
            assert_eq!(levenshtein_distance(&x, &y), 3);
            assert_eq!(levenshtein_distance(&y, &x), 3);
        }
        #[derive(PartialEq, Eq, Hash)]
        struct Token(u32);
        let x: Vec<_> = (0..4096).map(Token).collect();
        let y: Vec<_> = std::iter::once(u32::MAX)
            .chain(1..4098)
            .map(Token)
            .collect();
        check(&x, &y);
        assert_eq!(levenshtein_wavefront(&x, &y, 4096), Some(3));
        assert_eq!(levenshtein_wavefront(&y, &x, 4096), Some(3));
    }

    #[test]
    fn test_levenshtein_distance_with_edits() {
        let sequences: Vec<_> = exhaustive_sequences(0u8..2, 0..=5).collect();
        for x in &sequences {
            for y in &sequences {
                check_edits(x, y);
            }
        }
        let mut rng = Xorshift::default();
        // Halves cross scalar, AVX2, and AVX-512 boundaries.
        for m in [1, 2, 8, 16, 24]
            .into_iter()
            .flat_map(|blocks| blocks * 64 - 1..=blocks * 64 + 1)
        {
            for alphabet in [2, 26, 100_000] {
                let x: Vec<u32> = (0..m).map(|_| rng.random(0..alphabet)).collect();
                let y: Vec<u32> = (0..m + 7).map(|_| rng.random(0..alphabet)).collect();
                check_edits(&x, &y);
            }
            let x: Vec<u32> = (0..m).map(|i| (i % 2) as u32).collect();
            check_edits(&x, &x);
            check_edits(&vec![0u32; m], &vec![1u32; m]);
            let mut y = x.clone();
            y.insert(0, u32::MAX);
            y.drain(m / 4..m / 2);
            y.extend(std::iter::repeat_n(u32::MAX, m / 2));
            check_edits(&x, &y);
        }
        check_edits(&[1], &vec![0; 4096]);
        check_edits(&[0, 1], &vec![1; 4096]);
        #[derive(PartialEq, Eq, Hash)]
        struct Token(u32);
        let x: Vec<_> = (0..1538).map(Token).collect();
        let y: Vec<_> = (100..1700).map(Token).collect();
        check_edits(&x, &y);
    }

    #[test]
    fn test_levenshtein_distance_prefix_scores() {
        // Absent prefixes reach both sides of the flat-row boundary.
        // The larger patterns reach staggered and dense kernels with a one-bit tail.
        for (m, leading) in [(65, 64), (65, 65), (65, 66), (513, 0), (2049, 0)] {
            let x = vec![0u8; m];
            let mut y = vec![1; 65_539];
            y[leading..leading + m / 2].fill(0);
            y[leading + m..leading + 2 * m].fill(0);
            let mut len = 0;
            let mut zeros = 0;
            let distance = levenshtein_distance_impl(x.iter(), y.iter(), Simd::detect(), |score| {
                zeros += usize::from(y[len] == 0);
                len += 1;
                assert_eq!(score, m.max(len) - m.min(zeros));
            });
            assert_eq!(len, y.len());
            assert_eq!(distance, y.len() - m);
        }
    }
}
