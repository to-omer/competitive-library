use std::ops::Range;

/// Packs eight queries per block. Requires `n <= u32::MAX` and at least three columns.
pub fn pack<const N: usize>(
    n: usize,
    queries: impl IntoIterator<Item = (Range<usize>, usize)>,
) -> (Vec<[[u32; 8]; N]>, usize) {
    let mut states = Vec::new();
    let mut count = 0usize;
    for (range, k) in queries {
        assert!(range.end <= n && k < range.len());
        if count.is_multiple_of(8) {
            states.push([[0; 8]; N]);
        }
        let state = states.last_mut().unwrap();
        state[0][count % 8] = range.start as u32;
        state[1][count % 8] = range.end as u32;
        state[2][count % 8] = k as u32;
        count += 1;
    }
    (states, count)
}

#[cfg(target_arch = "x86_64")]
// A word holds a 24-bit base and four two-bit ranks relative to that base.
pub const TABLE: [([u8; 8], [u32; 2]); 256] = {
    let mut table = [([0; 8], [0; 2]); 256];
    let mut m = 0;
    while m < 256 {
        let (mut ones, mut i) = (0, 0);
        while i < 8 {
            let high = m >> i & 1 != 0;
            table[m].0[if high { 7 - ones } else { i - ones }] = i as u8;
            let word = &mut table[m].1[i / 4];
            if i % 4 == 0 {
                *word = (ones as u32) << 8;
            }
            *word |= (ones as u32 - (*word >> 8)) << (2 * (i % 4));
            ones += high as usize;
            i += 1;
        }
        m += 1;
    }
    table
};

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,popcnt")]
#[inline]
/// # Safety
/// Both endpoints of each query must index the packed rank table.
/// Pass the number of zeros for a stable partition with a fourth (key) column,
/// or the sequence length for a reversed high partition with three columns.
pub unsafe fn advance<const N: usize>(prefix: &[u32], states: &mut [[[u32; 8]; N]], offset: usize) {
    use std::arch::x86_64::*;
    let size = _mm256_set1_epi32(offset as i32);
    for state in states {
        let [left, right, rank, rest @ ..] = &mut state[..] else {
            unreachable!()
        };
        // SAFETY: states have eight lanes and both endpoints index prefix.
        unsafe {
            let l = _mm256_loadu_si256(left.as_ptr().cast());
            let r = _mm256_loadu_si256(right.as_ptr().cast());
            let k = _mm256_loadu_si256(rank.as_ptr().cast());
            let rank1 = |pos| {
                let index = _mm256_srli_epi32::<2>(pos);
                let word = _mm256_i32gather_epi32::<4>(prefix.as_ptr().cast(), index);
                let shift = _mm256_and_si256(_mm256_add_epi32(pos, pos), _mm256_set1_epi32(6));
                let local = _mm256_and_si256(_mm256_srlv_epi32(word, shift), _mm256_set1_epi32(3));
                _mm256_add_epi32(_mm256_srli_epi32::<8>(word), local)
            };
            let a = rank1(l);
            let b = rank1(r);
            let l0 = _mm256_sub_epi32(l, a);
            let r0 = _mm256_sub_epi32(r, b);
            let count = _mm256_sub_epi32(r0, l0);
            let low = _mm256_cmpgt_epi32(count, k);
            // Offline ranks are unique, so the high half may be reversed.
            // Online queries follow stable partitions and accumulate the key.
            let (l1, r1) = if let [index] = rest {
                let x = _mm256_loadu_si256(index.as_ptr().cast());
                let high = _mm256_xor_si256(low, _mm256_set1_epi32(-1));
                let next = _mm256_sub_epi32(_mm256_add_epi32(x, x), high);
                _mm256_storeu_si256(index.as_mut_ptr().cast(), next);
                (_mm256_add_epi32(size, a), _mm256_add_epi32(size, b))
            } else {
                (_mm256_sub_epi32(size, b), _mm256_sub_epi32(size, a))
            };
            let ll = _mm256_blendv_epi8(l1, l0, low);
            let rr = _mm256_blendv_epi8(r1, r0, low);
            _mm256_storeu_si256(left.as_mut_ptr().cast(), ll);
            _mm256_storeu_si256(right.as_mut_ptr().cast(), rr);
            _mm256_storeu_si256(
                rank.as_mut_ptr().cast(),
                _mm256_sub_epi32(k, _mm256_andnot_si256(low, count)),
            );
        }
    }
}
