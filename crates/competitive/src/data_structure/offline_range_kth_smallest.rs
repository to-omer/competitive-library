use super::{RadixSortKey, SliceSortExt, wavelet_matrix_batch};
use std::{mem, ops::Range};

/// Returns the original positions of the zero-based order statistics, breaking ties
/// by position. For one batch on at most `u32::MAX` elements this uses O(n + q)
/// space and is faster than building a `WaveletMatrix` for long sequences.
/// Use the matrix for online queries or arbitrary ordered keys.
pub fn offline_range_kth_smallest<T>(
    values: &[T],
    queries: impl IntoIterator<Item = (Range<usize>, usize)>,
) -> Vec<usize>
where
    T: RadixSortKey,
{
    let n = values.len();
    assert!(u32::try_from(n).is_ok());
    let (mut states, count) = wavelet_matrix_batch::pack(n, queries);
    let mut order: Vec<_> = values.iter().copied().zip(0..n as u32).collect();
    order.radix_sort_by_key(|&(x, _)| x);
    let mut codes = vec![0; n];
    for (rank, &(_, i)) in order.iter().enumerate() {
        codes[i as usize] = rank as u32;
    }
    let mut next = vec![0; n];
    let bits = usize::BITS - n.saturating_sub(1).leading_zeros();
    #[cfg(target_arch = "x86_64")]
    let packed =
        n <= 0xff_ffff && is_x86_feature_detected!("avx2") && is_x86_feature_detected!("popcnt");
    #[cfg(not(target_arch = "x86_64"))]
    let packed = false;
    let mut prefix = vec![0; if packed { n / 4 + 1 } else { n + 1 }];
    for bit in (0..bits).rev() {
        #[cfg(target_arch = "x86_64")]
        if packed {
            // SAFETY: features checked above. Both endpoints stay in 0..=n,
            // including padded queries, and n fits in a signed gather index.
            unsafe { step_avx2(&codes, &mut next, &mut prefix, &mut states, bit) };
            mem::swap(&mut codes, &mut next);
            continue;
        }
        partition(&codes, &mut next, &mut prefix, bit, 0, n);
        for [left, right, rank] in &mut states {
            for i in 0..8 {
                let l = prefix[left[i] as usize];
                let r = prefix[right[i] as usize];
                let zeros = right[i] - r - (left[i] - l);
                if rank[i] < zeros {
                    left[i] -= l;
                    right[i] -= r;
                } else {
                    left[i] = n as u32 - r;
                    right[i] = n as u32 - l;
                    rank[i] -= zeros;
                }
            }
        }
        mem::swap(&mut codes, &mut next);
    }
    (0..count)
        .map(|i| {
            let k = codes[states[i / 8][0][i % 8] as usize];
            order[k as usize].1 as usize
        })
        .collect()
}

// Reversing the high half lets both partitions grow inwards without a counting
// pass. The unique ranks retain the original tie order even after reversals.
#[inline]
fn partition(
    codes: &[u32],
    next: &mut [u32],
    prefix: &mut [u32],
    bit: u32,
    mut low: usize,
    mut high: usize,
) {
    let n = next.len();
    for (&x, p) in codes.iter().zip(&mut *prefix) {
        *p = (n - high) as u32;
        let one = x >> bit & 1 != 0;
        high -= one as usize;
        next[if one { high } else { low }] = x;
        low += !one as usize;
    }
    prefix[codes.len()] = (n - high) as u32;
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,popcnt")]
/// # Safety
/// Both buffers must have length n < 2^24, prefix has n / 4 + 1 slots, and
/// every query must be valid or an empty range with rank zero.
unsafe fn step_avx2(
    codes: &[u32],
    next: &mut [u32],
    prefix: &mut [u32],
    states: &mut [[[u32; 8]; 3]],
    bit: u32,
) {
    use std::arch::x86_64::*;
    let n = codes.len();
    let mut ones = 0;
    let split = (n / 8).saturating_sub(1) * 8;
    let shift = _mm_cvtsi32_si128((31 - bit) as i32);
    for i in (0..split).step_by(8) {
        // SAFETY: at least 16 slots remain between the two output cursors.
        unsafe {
            let v = _mm256_loadu_si256(codes.as_ptr().add(i).cast());
            let mask = _mm256_movemask_ps(_mm256_castsi256_ps(_mm256_sll_epi32(v, shift)));
            let (perm, counts) = &wavelet_matrix_batch::TABLE[mask as usize];
            prefix[i / 4] = ((ones as u32) << 8) + counts[0];
            prefix[i / 4 + 1] = ((ones as u32) << 8) + counts[1];
            let index = _mm256_cvtepu8_epi32(_mm_loadl_epi64(perm.as_ptr().cast()));
            let packed = _mm256_permutevar8x32_epi32(v, index);
            _mm256_storeu_si256(next.as_mut_ptr().add(i - ones).cast(), packed);
            _mm256_storeu_si256(next.as_mut_ptr().add(n - ones - 8).cast(), packed);
            ones += mask.count_ones() as usize;
        }
    }
    let mut tail = [0; 16];
    partition(
        &codes[split..],
        next,
        &mut tail,
        bit,
        split - ones,
        n - ones,
    );
    for (word, ranks) in prefix[split / 4..]
        .iter_mut()
        .zip(tail[..=n - split].chunks(4))
    {
        *word = ranks[0] << 8;
        for (offset, &rank) in ranks.iter().enumerate() {
            *word |= (rank - ranks[0]) << (2 * offset);
        }
    }
    // SAFETY: the caller supplied valid endpoints and we built all n + 1 ranks.
    unsafe { wavelet_matrix_batch::advance(prefix, states, n) };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::{Xorshift, testutil::sequence_cases};

    #[test]
    fn stable_positions() {
        let mut rng = Xorshift::default();
        for values in sequence_cases(&mut rng, i32::MIN..=i32::MAX, 0..=80) {
            let n = values.len();
            let mut queries = Vec::new();
            let mut expected = Vec::new();
            for l in 0..n {
                for r in l + 1..=n {
                    let mut order: Vec<_> = (l..r).collect();
                    order.sort_by_key(|&i| values[i]);
                    queries.extend((0..r - l).map(|k| (l..r, k)));
                    expected.extend(order);
                }
            }
            assert_eq!(offline_range_kth_smallest(&values, queries), expected);
        }
    }
}
