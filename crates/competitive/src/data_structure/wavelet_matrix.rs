#[cfg(target_arch = "x86_64")]
use super::wavelet_matrix_batch;
use super::{
    AbelianGroup, AbelianMonoid, AdditiveOperation, BinaryIndexedTree, BitVector, Compressor,
    OrderedCompressor, RankSelectDictionaries, SegmentTree, VecCompress,
};
use std::{
    mem::{self, MaybeUninit},
    ops::{BitXor, Range},
};

const ACCESS: u8 = 0;
const RANK: u8 = 1;
const QUANTILE: u8 = 2;
const RANK_LESSTHAN: u8 = 3;

#[derive(Debug, Clone)]
#[repr(C)]
struct WaveletMatrixQuadBlock {
    lo: u64,
    hi: u64,
    rank: [u32; 4],
}

#[derive(Debug, Clone)]
struct WaveletMatrixQuadVector {
    blocks: Vec<WaveletMatrixQuadBlock>,
    starts: [usize; 4],
    select_samples: [Vec<usize>; 4],
}

impl WaveletMatrixQuadVector {
    #[inline(always)]
    fn from_words(low: &[u64], high: Option<&[u64]>, len: usize) -> Self {
        let mut blocks = Vec::with_capacity(len / 64 + 1);
        let mut rank = [0; 4];
        for (word, &lo) in low.iter().enumerate() {
            let count = (len - word * 64).min(64);
            let hi = high.map_or(0, |high| high[word]);
            blocks.push(WaveletMatrixQuadBlock { lo, hi, rank });
            let low = lo.count_ones();
            let high = hi.count_ones();
            let both = (lo & hi).count_ones();
            rank[0] += count as u32 - low - (high - both);
            rank[1] += low - both;
            rank[2] += high - both;
            rank[3] += both;
        }
        if len.is_multiple_of(64) {
            blocks.push(WaveletMatrixQuadBlock { lo: 0, hi: 0, rank });
        }
        // Two stable binary partitions order the children as 0, 2, 1, 3.
        let starts = [
            0,
            (rank[0] as usize + rank[2] as usize),
            rank[0] as usize,
            rank[0] as usize + rank[2] as usize + rank[1] as usize,
        ];
        let mut select_samples: [Vec<usize>; 4] = std::array::from_fn(|_| Vec::new());
        for (i, block) in blocks.iter().enumerate().take(len.div_ceil(64)) {
            for digit in 0..4 {
                let start = block.rank[digit] as usize;
                let end = blocks
                    .get(i + 1)
                    .map_or(rank[digit], |next| next.rank[digit])
                    as usize;
                if start.div_ceil(128) != end.div_ceil(128) {
                    select_samples[digit].push(i);
                }
            }
        }
        Self {
            blocks,
            starts,
            select_samples,
        }
    }

    #[inline]
    fn ranks(&self, position: usize) -> [usize; 4] {
        let block = &self.blocks[position / 64];
        let mask = !(u64::MAX << (position % 64));
        let low = (block.lo & mask).count_ones() as usize;
        let high = (block.hi & mask).count_ones() as usize;
        let both = (block.lo & block.hi & mask).count_ones() as usize;
        [
            block.rank[0] as usize + position % 64 - low - (high - both),
            block.rank[1] as usize + low - both,
            block.rank[2] as usize + high - both,
            block.rank[3] as usize + both,
        ]
    }

    #[inline]
    fn rank(&self, digit: usize, position: usize) -> usize {
        let block = &self.blocks[position / 64];
        let low = if digit & 1 != 0 { block.lo } else { !block.lo };
        let high = if digit & 2 != 0 { block.hi } else { !block.hi };
        block.rank[digit] as usize
            + (low & high & !(u64::MAX << (position % 64))).count_ones() as usize
    }

    fn select(&self, digit: usize, k: usize) -> usize {
        let sample = k / 128;
        let start = self.select_samples[digit][sample];
        let end = self.select_samples[digit]
            .get(sample + 1)
            .map_or(self.blocks.len(), |&word| word + 1);
        let word = start
            + self.blocks[start..end].partition_point(|block| block.rank[digit] as usize <= k)
            - 1;
        let block = &self.blocks[word];
        let lo = if digit & 1 != 0 { block.lo } else { !block.lo };
        let hi = if digit & 2 != 0 { block.hi } else { !block.hi };
        word * 64 + BitVector::select_word(lo & hi, k - block.rank[digit] as usize)
    }

    #[inline]
    fn access_rank(&self, position: usize) -> (usize, usize) {
        let block = &self.blocks[position / 64];
        let offset = position % 64;
        let digit =
            ((block.lo >> offset) & 1) as usize | (((block.hi >> offset) & 1) as usize) << 1;
        (digit, self.rank(digit, position))
    }

    #[inline]
    fn quantile_step(&self, range: Range<usize>, k: &mut usize) -> (usize, Range<usize>) {
        let start = self.ranks(range.start);
        let end = self.ranks(range.end);
        let p1 = end[0] - start[0];
        let p2 = p1 + end[1] - start[1];
        let p3 = range.end - range.start - (end[3] - start[3]);
        let digit = (*k >= p1) as usize + (*k >= p2) as usize + (*k >= p3) as usize;
        *k -= [0, p1, p2, p3][digit];
        let base = self.starts[digit];
        (digit, base + start[digit]..base + end[digit])
    }
}

#[cfg(target_arch = "x86_64")]
mod simd {
    use super::{BitVector, WaveletMatrixQuadVector, wavelet_matrix_batch};
    use std::arch::x86_64::*;

    macro_rules! pack_words {
        ($name:ident, $feature:literal, $width:literal, $load:ident, $prepare:expr, $mask:expr) => {
            #[target_feature(enable = $feature)]
            #[inline]
            pub fn $name(indices: &[u32], bit: usize) -> Vec<u64> {
                let mut result = Vec::with_capacity(indices.len().div_ceil(64));
                let argument = ($prepare)(bit);
                for chunk in indices.chunks(64) {
                    let (vectors, tail) = chunk.as_chunks::<$width>();
                    let mut word = 0;
                    for (i, vector) in vectors.iter().enumerate() {
                        // SAFETY: each array contains one initialized vector.
                        let v = unsafe { $load(vector.as_ptr().cast()) };
                        word |= (($mask)(v, argument) as u64) << (i * $width);
                    }
                    for (j, &value) in tail.iter().enumerate() {
                        word |= u64::from(value >> bit & 1) << (vectors.len() * $width + j);
                    }
                    result.push(word);
                }
                result
            }
        };
    }

    pack_words!(
        pack_words_avx2,
        "avx2,popcnt",
        8,
        _mm256_loadu_si256,
        |bit: usize| _mm_cvtsi32_si128((31 - bit) as i32),
        |v, shift| _mm256_movemask_ps(_mm256_castsi256_ps(_mm256_sll_epi32(v, shift)))
    );
    pack_words!(
        pack_words_avx512,
        "avx512f,popcnt",
        16,
        _mm512_loadu_si512,
        |bit: usize| _mm512_set1_epi32(1 << bit),
        _mm512_test_epi32_mask
    );

    macro_rules! partition {
        ($name:ident, $feature:literal, $width:literal, $mask:ty, $masked:literal, $store:expr) => {
            #[target_feature(enable = $feature)]
            #[inline]
            /// # Safety
            /// Each input has one partition bit, `zeros` counts the zero bits
            /// and the output has the same length as the input.
            pub unsafe fn $name(indices: &[u32], words: &[u64], zeros: usize, next: &mut [u32]) {
                let (mut zero, mut one) = (0, zeros);
                for (chunk, &word) in indices.chunks(64).zip(words) {
                    let mut i = 0;
                    while i + $width <= chunk.len()
                        && ($masked || (zero + $width <= zeros && next.len() - one >= $width))
                    {
                        let mask = (word >> i) as $mask;
                        // SAFETY: masked stores write only the selected lanes. Full
                        // stores have room in both runs and later writes replace the suffixes.
                        unsafe {
                            ($store)(
                                chunk.as_ptr().add(i),
                                next.as_mut_ptr().add(zero),
                                next.as_mut_ptr().add(one),
                                mask,
                            );
                        }
                        let ones = mask.count_ones() as usize;
                        zero += $width - ones;
                        one += ones;
                        i += $width;
                    }
                    for (j, &value) in chunk.iter().enumerate().skip(i) {
                        let bit = word >> j & 1 != 0;
                        next[if bit { one } else { zero }] = value;
                        zero += !bit as usize;
                        one += bit as usize;
                    }
                }
            }
        };
    }

    partition!(
        partition_avx2,
        "avx2,popcnt",
        8,
        u8,
        false,
        |src: *const u32, low: *mut u32, high: *mut u32, mask: u8| {
            let v = _mm256_loadu_si256(src.cast());
            let select = |mask: u8| {
                let perm = &wavelet_matrix_batch::TABLE[mask as usize].0;
                let index = _mm256_cvtepu8_epi32(_mm_loadl_epi64(perm.as_ptr().cast()));
                _mm256_permutevar8x32_epi32(v, index)
            };
            _mm256_storeu_si256(low.cast(), select(mask));
            _mm256_storeu_si256(high.cast(), select(!mask));
        }
    );
    partition!(
        partition_avx512,
        "avx512f,popcnt",
        16,
        u16,
        true,
        |src: *const u32, low: *mut u32, high: *mut u32, mask: u16| {
            let v = _mm512_loadu_si512(src.cast());
            _mm512_mask_compressstoreu_epi32(low.cast(), !mask, v);
            _mm512_mask_compressstoreu_epi32(high.cast(), mask, v);
        }
    );

    #[target_feature(enable = "avx2,popcnt")]
    /// # Safety
    /// The layers must describe the same sequence of length n < 2^24.
    /// Query ranges and ranks must be valid or zero padding.
    pub unsafe fn quantile_avx2(
        layers: &[BitVector],
        zeros: &[usize],
        states: &mut [[[u32; 8]; 4]],
        n: usize,
    ) {
        let mut prefix = vec![0; n / 4 + 1];
        for (layer, &zero) in layers.iter().zip(zeros) {
            for (block, chunk) in layer.blocks().iter().zip(prefix.chunks_mut(16)) {
                let mut rank = block.rank as u32;
                for (i, pair) in chunk.chunks_mut(2).enumerate() {
                    let mask = (block.bits >> (8 * i)) as u8;
                    let counts = wavelet_matrix_batch::TABLE[mask as usize].1;
                    pair[0] = (rank << 8) + counts[0];
                    if pair.len() == 2 {
                        pair[1] = (rank << 8) + counts[1];
                    }
                    rank += mask.count_ones();
                }
            }
            // SAFETY: stable partitions keep endpoints in 0..=n, including empty lanes.
            unsafe { wavelet_matrix_batch::advance(&prefix, states, zero) };
        }
    }

    #[target_feature(enable = "avx512f,avx512vpopcntdq")]
    #[inline]
    fn greater_avx512(a: __m512i, b: __m512i) -> __m512i {
        _mm512_maskz_set1_epi64(_mm512_cmpgt_epi64_mask(a, b), -1)
    }

    #[target_feature(enable = "avx512f,avx512vpopcntdq")]
    /// # Safety
    /// Vectors and zeros must describe the same binary wavelet matrix. The initial endpoints
    /// in each state must lie in `0..=len` for that matrix.
    pub unsafe fn rank_lessthan_avx512(
        vectors: &[BitVector],
        zeros: &[usize],
        states: &mut [[usize; 4]],
    ) {
        for chunk in states.as_chunks_mut::<8>().0 {
            let mut starts = [0u64; 8];
            let mut ends = [0u64; 8];
            let mut keys = [0u64; 8];
            let mut values = [0u64; 8];
            for (i, state) in chunk.iter().enumerate() {
                starts[i] = state[0] as u64;
                ends[i] = state[1] as u64;
                keys[i] = state[2] as u64;
            }
            // SAFETY: each initialized array contains one full vector.
            let (mut start, mut end, key) = unsafe {
                (
                    _mm512_loadu_si512(starts.as_ptr().cast()),
                    _mm512_loadu_si512(ends.as_ptr().cast()),
                    _mm512_loadu_si512(keys.as_ptr().cast()),
                )
            };
            let mut value = _mm512_setzero_si512();
            let one = _mm512_set1_epi64(1);
            for (level, vector) in vectors.iter().enumerate() {
                let d = vectors.len() - 1 - level;
                let base = vector.blocks().as_ptr().cast::<i64>();
                let rank1 = |position| {
                    let offset = _mm512_and_si512(position, _mm512_set1_epi64(63));
                    let index =
                        _mm512_sllv_epi64(_mm512_srlv_epi64(position, _mm512_set1_epi64(6)), one);
                    // SAFETY: stable partition ranks preserve endpoints in 0..=len.
                    // Each block within that range stores two consecutive 64-bit fields.
                    let (bits, prefix) = unsafe {
                        (
                            _mm512_i64gather_epi64::<8>(index, base),
                            _mm512_i64gather_epi64::<8>(_mm512_add_epi64(index, one), base),
                        )
                    };
                    let mask = _mm512_sub_epi64(_mm512_sllv_epi64(one, offset), one);
                    _mm512_add_epi64(prefix, _mm512_popcnt_epi64(_mm512_and_si512(bits, mask)))
                };
                let rank = rank1(start);
                let end_rank = rank1(end);
                let start0 = _mm512_sub_epi64(start, rank);
                let end0 = _mm512_sub_epi64(end, end_rank);
                let count = _mm512_sub_epi64(end0, start0);
                let mask = greater_avx512(
                    _mm512_and_si512(_mm512_srlv_epi64(key, _mm512_set1_epi64(d as i64)), one),
                    _mm512_setzero_si512(),
                );
                let zero = _mm512_set1_epi64(zeros[level] as i64);
                start = _mm512_or_si512(
                    _mm512_andnot_si512(mask, start0),
                    _mm512_and_si512(mask, _mm512_add_epi64(zero, rank)),
                );
                end = _mm512_or_si512(
                    _mm512_andnot_si512(mask, end0),
                    _mm512_and_si512(mask, _mm512_add_epi64(zero, end_rank)),
                );
                value = _mm512_add_epi64(value, _mm512_and_si512(mask, count));
            }
            // SAFETY: values has space for one full vector.
            unsafe { _mm512_storeu_si512(values.as_mut_ptr().cast(), value) };
            for (i, state) in chunk.iter_mut().enumerate() {
                state[3] = values[i] as usize;
            }
        }
    }

    #[target_feature(enable = "avx512f,avx512vpopcntdq")]
    /// # Safety
    /// Layers must describe the same quad wavelet matrix, and each state's initial endpoints
    /// must lie in `0..=len` for that matrix. Each rank must be valid for its range, or the
    /// state must have an empty range and rank zero (batch padding).
    pub unsafe fn quad_avx512(layers: &[WaveletMatrixQuadVector], states: &mut [[usize; 4]]) {
        for chunk in states.as_chunks_mut::<8>().0 {
            let mut starts = [0u64; 8];
            let mut ends = [0u64; 8];
            let mut keys = [0u64; 8];
            let mut result = [0u64; 8];
            for (i, s) in chunk.iter().enumerate() {
                starts[i] = s[0] as u64;
                ends[i] = s[1] as u64;
                keys[i] = s[2] as u64;
            }
            // SAFETY: each initialized array contains one full vector.
            let (mut start, mut end, mut key) = unsafe {
                (
                    _mm512_loadu_si512(starts.as_ptr().cast()),
                    _mm512_loadu_si512(ends.as_ptr().cast()),
                    _mm512_loadu_si512(keys.as_ptr().cast()),
                )
            };
            let mut code = _mm512_set1_epi64(0);
            let one = _mm512_set1_epi64(1);
            macro_rules! blend {
                ($m:expr,$x:expr,$y:expr) => {
                    _mm512_or_si512(_mm512_andnot_si512($m, $x), _mm512_and_si512($m, $y))
                };
            }
            for layer in layers {
                let base = layer.blocks.as_ptr().cast::<i64>();
                let ranks = |pos| {
                    let offset = _mm512_and_si512(pos, _mm512_set1_epi64(63));
                    let mask = _mm512_sub_epi64(_mm512_sllv_epi64(one, offset), one);
                    let i = _mm512_sllv_epi64(
                        _mm512_srlv_epi64(pos, _mm512_set1_epi64(6)),
                        _mm512_set1_epi64(2),
                    );
                    // SAFETY: stable partitions keep positions in 0..=len, including padding.
                    // Each block stores four 64-bit fields.
                    let (lo, hi, p01, p23) = unsafe {
                        (
                            _mm512_i64gather_epi64::<8>(i, base),
                            _mm512_i64gather_epi64::<8>(_mm512_add_epi64(i, one), base),
                            _mm512_i64gather_epi64::<8>(
                                _mm512_add_epi64(i, _mm512_set1_epi64(2)),
                                base,
                            ),
                            _mm512_i64gather_epi64::<8>(
                                _mm512_add_epi64(i, _mm512_set1_epi64(3)),
                                base,
                            ),
                        )
                    };
                    let lo = _mm512_and_si512(lo, mask);
                    let hi = _mm512_and_si512(hi, mask);
                    let a = _mm512_popcnt_epi64(lo);
                    let b = _mm512_popcnt_epi64(hi);
                    let c = _mm512_popcnt_epi64(_mm512_and_si512(lo, hi));
                    let r0 = _mm512_add_epi64(
                        _mm512_and_si512(p01, _mm512_set1_epi64(u32::MAX as i64)),
                        _mm512_sub_epi64(_mm512_sub_epi64(offset, a), _mm512_sub_epi64(b, c)),
                    );
                    let r1 = _mm512_add_epi64(
                        _mm512_srlv_epi64(p01, _mm512_set1_epi64(32)),
                        _mm512_sub_epi64(a, c),
                    );
                    let r2 = _mm512_add_epi64(
                        _mm512_and_si512(p23, _mm512_set1_epi64(u32::MAX as i64)),
                        _mm512_sub_epi64(b, c),
                    );
                    let r3 = _mm512_sub_epi64(_mm512_sub_epi64(_mm512_sub_epi64(pos, r0), r1), r2);
                    [r0, r1, r2, r3]
                };
                let l = ranks(start);
                let r = ranks(end);
                let low_count =
                    _mm512_sub_epi64(_mm512_add_epi64(r[0], r[1]), _mm512_add_epi64(l[0], l[1]));
                let high = greater_avx512(key, _mm512_sub_epi64(low_count, one));
                key = _mm512_sub_epi64(key, _mm512_and_si512(high, low_count));
                let l0 = blend!(high, l[0], l[2]);
                let r0 = blend!(high, r[0], r[2]);
                let l1 = blend!(high, l[1], l[3]);
                let r1 = blend!(high, r[1], r[3]);
                let count0 = _mm512_sub_epi64(r0, l0);
                let low = greater_avx512(key, _mm512_sub_epi64(count0, one));
                key = _mm512_sub_epi64(key, _mm512_and_si512(low, count0));
                let base0 = blend!(
                    high,
                    _mm512_set1_epi64(layer.starts[0] as i64),
                    _mm512_set1_epi64(layer.starts[2] as i64)
                );
                let base1 = blend!(
                    high,
                    _mm512_set1_epi64(layer.starts[1] as i64),
                    _mm512_set1_epi64(layer.starts[3] as i64)
                );
                let offset = blend!(low, base0, base1);
                start = _mm512_add_epi64(offset, blend!(low, l0, l1));
                end = _mm512_add_epi64(offset, blend!(low, r0, r1));
                code = _mm512_or_si512(
                    _mm512_sllv_epi64(code, _mm512_set1_epi64(2)),
                    _mm512_or_si512(
                        _mm512_and_si512(high, _mm512_set1_epi64(2)),
                        _mm512_and_si512(low, one),
                    ),
                );
            }
            // SAFETY: result has space for one full vector.
            unsafe { _mm512_storeu_si512(result.as_mut_ptr().cast(), code) };
            for (i, s) in chunk.iter_mut().enumerate() {
                s[3] = result[i] as usize;
            }
        }
    }
}

/// Online order statistics and bounded folds on a fixed sequence. For offline additions use `PointAddRectangleFold`.
#[derive(Debug, Clone)]
pub struct WaveletMatrix<T> {
    len: usize,
    bit_length: usize,
    zeros: Vec<usize>,
    bit_vectors: Vec<BitVector>,
    // Binary layers preserve callback coordinates and support weighted queries.
    quad_vectors: Vec<WaveletMatrixQuadVector>,
    compress: VecCompress<T>,
    #[cfg(target_arch = "x86_64")]
    has_avx512_vpopcntdq: bool,
}

impl<T> WaveletMatrix<T>
where
    T: Ord + Clone,
{
    pub fn new(v: Vec<T>) -> Self {
        if v.len() <= u32::MAX as usize {
            #[cfg(target_arch = "x86_64")]
            if is_x86_feature_detected!("popcnt") {
                if is_x86_feature_detected!("avx512f") {
                    // SAFETY: AVX-512F and POPCNT are available and all indices fit in u32.
                    return unsafe { Self::new_avx512(v) };
                }
                if is_x86_feature_detected!("avx2") {
                    // SAFETY: AVX2 and POPCNT are available and all indices fit in u32.
                    return unsafe { Self::new_avx2(v) };
                }
            }
            Self::from_values(
                v,
                |i| i as u32,
                |i| i as usize,
                |indices, d| Self::pack_words(indices, |i| (i >> d) & 1 != 0),
                Self::partition,
            )
        } else {
            Self::from_values(
                v,
                |i| i,
                |i| i,
                |indices, d| Self::pack_words(indices, |i| (i >> d) & 1 != 0),
                Self::partition,
            )
        }
    }

    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2,popcnt")]
    /// # Safety
    /// The number of values must fit in u32.
    unsafe fn new_avx2(v: Vec<T>) -> Self {
        Self::from_values(
            v,
            |i| i as u32,
            |i| i as usize,
            |indices, d| simd::pack_words_avx2(indices, d),
            |indices, words, zeros, next| {
                // SAFETY: from_values counts zeros in these words and supplies an equal-sized buffer.
                unsafe { simd::partition_avx2(indices, words, zeros, next) };
            },
        )
    }

    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx512f,popcnt")]
    /// # Safety
    /// The number of values must fit in u32.
    unsafe fn new_avx512(v: Vec<T>) -> Self {
        Self::from_values(
            v,
            |i| i as u32,
            |i| i as usize,
            |indices, d| simd::pack_words_avx512(indices, d),
            |indices, words, zeros, next| {
                // SAFETY: from_values packs the bits of the indices, counts their zeros
                // and provides an output buffer with the same length.
                unsafe { simd::partition_avx512(indices, words, zeros, next) };
            },
        )
    }

    fn pack_words<I: Copy>(indices: &[I], bit: impl Fn(I) -> bool) -> Vec<u64> {
        indices
            .chunks(64)
            .map(|chunk| {
                chunk
                    .iter()
                    .enumerate()
                    .fold(0, |word, (i, &index)| word | ((bit(index) as u64) << i))
            })
            .collect()
    }

    fn partition<I: Copy>(indices: &[I], words: &[u64], mut one: usize, next: &mut [I]) {
        let mut zero = 0;
        for (chunk, &word) in indices.chunks(64).zip(words) {
            if word == 0 {
                next[zero..zero + chunk.len()].copy_from_slice(chunk);
                zero += chunk.len();
            } else if word == u64::MAX {
                next[one..one + chunk.len()].copy_from_slice(chunk);
                one += chunk.len();
            } else {
                for (i, &index) in chunk.iter().enumerate() {
                    let bit = (word >> i) & 1 != 0;
                    next[if bit { one } else { zero }] = index;
                    zero += !bit as usize;
                    one += bit as usize;
                }
            }
        }
    }

    #[inline(always)]
    fn from_values<I: Copy>(
        v: Vec<T>,
        code: impl Fn(usize) -> I,
        index: impl Fn(I) -> usize,
        pack: impl Fn(&[I], usize) -> Vec<u64>,
        partition: impl Fn(&[I], &[u64], usize, &mut [I]),
    ) -> Self {
        let len = v.len();
        let mut sorted: Vec<_> = v
            .into_iter()
            .enumerate()
            .map(|(i, value)| (value, code(i)))
            .collect();
        sorted.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        let mut values = Vec::with_capacity(len);
        let mut indices = vec![code(0); len];
        for (value, i) in sorted {
            if values.last().is_none_or(|last| last != &value) {
                values.push(value);
            }
            indices[index(i)] = code(values.len() - 1);
        }
        let compress = VecCompress::from_sorted_unique(values);
        let bit_length = usize::BITS as usize - compress.size().leading_zeros() as usize;
        let mut bit_vectors = Vec::with_capacity(bit_length);
        let mut zeros = Vec::with_capacity(bit_length);
        let quad_bits =
            usize::BITS as usize - compress.size().saturating_sub(1).leading_zeros() as usize;
        let mut quad_vectors = Vec::with_capacity(quad_bits.div_ceil(2));
        let mut next = indices.clone();
        for d in (0..bit_length).rev() {
            let words = pack(&indices, d);
            if len <= u32::MAX as usize && d < quad_bits && (d % 2 == 1 || d + 1 == quad_bits) {
                if d % 2 == 1 {
                    let low = pack(&indices, d - 1);
                    quad_vectors.push(WaveletMatrixQuadVector::from_words(&low, Some(&words), len));
                } else {
                    quad_vectors.push(WaveletMatrixQuadVector::from_words(&words, None, len));
                }
            }
            let bits = BitVector::from_words(&words, len);
            let zero_count = bits.rank0(len);
            if d == 0 {
                zeros.push(zero_count);
                bit_vectors.push(bits);
                break;
            }
            partition(&indices, &words, zero_count, &mut next);
            zeros.push(zero_count);
            bit_vectors.push(bits);
            mem::swap(&mut indices, &mut next);
        }
        Self {
            len,
            bit_length,
            zeros,
            bit_vectors,
            quad_vectors,
            compress,
            #[cfg(target_arch = "x86_64")]
            has_avx512_vpopcntdq: is_x86_feature_detected!("avx512f")
                && is_x86_feature_detected!("avx512vpopcntdq"),
        }
    }

    pub fn new_with_init<F>(v: Vec<T>, mut f: F) -> Self
    where
        F: FnMut(usize, usize, T),
    {
        let this = Self::new(v.clone());
        if !this.quad_vectors.is_empty() {
            let bits = usize::BITS as usize
                - this.compress.size().saturating_sub(1).leading_zeros() as usize;
            for (mut k, value) in v.into_iter().enumerate() {
                if this.bit_length > bits {
                    f(this.bit_length - 1, k, value.clone());
                }
                for (level, vector) in this.quad_vectors.iter().enumerate() {
                    let d = (this.quad_vectors.len() - level - 1) * 2;
                    let (digit, rank) = vector.access_rank(k);
                    if d + 1 < bits {
                        let block = &vector.blocks[k / 64];
                        let high = block.rank[2] as usize
                            + block.rank[3] as usize
                            + (block.hi & !(u64::MAX << (k % 64))).count_ones() as usize;
                        let middle = if digit & 2 == 0 {
                            k - high
                        } else {
                            this.zeros[this.level(d + 1)] + high
                        };
                        f(d + 1, middle, value.clone());
                    }
                    k = vector.starts[digit] + rank;
                    f(d, k, value.clone());
                }
            }
            return this;
        }
        for (mut k, value) in v.into_iter().enumerate() {
            for d in (0..this.bit_length).rev() {
                let level = this.level(d);
                let (bit, rank1) = this.bit_vectors[level].access_rank1(k);
                k = if bit {
                    this.zeros[level] + rank1
                } else {
                    k - rank1
                };
                f(d, k, value.clone());
            }
        }
        this
    }

    fn level(&self, d: usize) -> usize {
        self.bit_length - 1 - d
    }

    fn rank1(&self, level: usize, k: usize) -> usize {
        self.bit_vectors[level].rank1(k)
    }

    fn reorder<U>(&self, level: usize, current: Vec<U>) -> Vec<U> {
        assert_eq!(current.len(), self.len);
        let mut next = Vec::with_capacity(self.len);
        next.resize_with(self.len, MaybeUninit::uninit);
        let mut zero = 0;
        let mut one = self.zeros[level];
        let mut current = current.into_iter();
        for block in self.bit_vectors[level].blocks() {
            let count = current.len().min(64);
            if block.bits == 0 || block.bits == u64::MAX {
                let offset = if block.bits == 0 { &mut zero } else { &mut one };
                for (slot, value) in next[*offset..*offset + count]
                    .iter_mut()
                    .zip(current.by_ref().take(count))
                {
                    slot.write(value);
                }
                *offset += count;
            } else {
                for (i, value) in current.by_ref().take(count).enumerate() {
                    let bit = (block.bits >> i) & 1 != 0;
                    next[if bit { one } else { zero }].write(value);
                    zero += !bit as usize;
                    one += bit as usize;
                }
            }
        }
        // SAFETY: the partition counts fill every slot once, and `MaybeUninit<U>` has `U`'s layout.
        unsafe {
            let mut next = mem::ManuallyDrop::new(next);
            Vec::from_raw_parts(next.as_mut_ptr().cast(), next.len(), next.capacity())
        }
    }

    fn range_by_index(&self, idx: usize, mut range: Range<usize>) -> Range<usize> {
        if !self.quad_vectors.is_empty() {
            for (level, vector) in self.quad_vectors.iter().enumerate() {
                if range.is_empty() {
                    break;
                }
                let digit = (idx >> ((self.quad_vectors.len() - level - 1) * 2)) & 3;
                range = vector.starts[digit] + vector.rank(digit, range.start)
                    ..vector.starts[digit] + vector.rank(digit, range.end);
            }
            return range;
        }
        for d in (0..self.bit_length - self.compress.size().is_power_of_two() as usize).rev() {
            if range.is_empty() {
                break;
            }
            let level = self.level(d);
            let start1 = self.rank1(level, range.start);
            let end1 = self.rank1(level, range.end);
            if ((idx >> d) & 1) != 0 {
                range.start = self.zeros[level] + start1;
                range.end = self.zeros[level] + end1;
            } else {
                range.start -= start1;
                range.end -= end1;
            }
        }
        range
    }

    /// # Safety
    /// The first count states must contain valid query ranges and ranks or zero padding.
    #[inline]
    unsafe fn batch<const OP: u8>(&self, states: &mut [[usize; 4]; 16], count: usize) {
        #[cfg(target_arch = "x86_64")]
        if count >= 8 && self.has_avx512_vpopcntdq {
            // SAFETY: both CPU features were detected. The caller checked the query
            // states for this matrix and initialized unused lanes to zero.
            unsafe {
                match OP {
                    QUANTILE if !self.quad_vectors.is_empty() => {
                        simd::quad_avx512(
                            &self.quad_vectors,
                            &mut states[..count.next_multiple_of(8)],
                        );
                        return;
                    }
                    RANK_LESSTHAN if self.compress.size() > 1 && self.len <= u32::MAX as usize => {
                        simd::rank_lessthan_avx512(
                            &self.bit_vectors,
                            &self.zeros,
                            &mut states[..count.next_multiple_of(8)],
                        );
                        return;
                    }
                    _ => {}
                }
            }
        }
        #[cfg(target_arch = "x86_64")]
        if is_x86_feature_detected!("popcnt") {
            // SAFETY: POPCNT is checked above.
            unsafe {
                self.batch_popcnt::<OP>(states, count);
            }
            return;
        }
        self.batch_inner::<OP>(states, count);
    }

    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "popcnt")]
    fn batch_popcnt<const OP: u8>(&self, states: &mut [[usize; 4]; 16], count: usize) {
        self.batch_inner::<OP>(states, count);
    }

    #[inline(always)]
    fn batch_inner<const OP: u8>(&self, states: &mut [[usize; 4]; 16], count: usize) {
        if OP == RANK_LESSTHAN && self.compress.size() <= 1 {
            for state in &mut states[..count] {
                state[3] = if state[2] == 0 {
                    0
                } else {
                    state[1] - state[0]
                };
            }
            return;
        }
        if !self.quad_vectors.is_empty() && matches!(OP, ACCESS | RANK | QUANTILE) {
            for (level, vector) in self.quad_vectors.iter().enumerate() {
                let d = (self.quad_vectors.len() - level - 1) * 2;
                #[cfg(target_arch = "x86_64")]
                let next = self
                    .quad_vectors
                    .get(level + 1)
                    .filter(|_| self.len >= 1048576 || (OP == ACCESS && self.len >= 262144));
                for state in &mut states[..count] {
                    if OP == ACCESS {
                        let (digit, rank) = vector.access_rank(state[0]);
                        state[0] = vector.starts[digit] + rank;
                        state[3] = state[3] * 4 + digit;
                    } else if OP == RANK {
                        let digit = (state[2] >> d) & 3;
                        state[0] = vector.starts[digit] + vector.rank(digit, state[0]);
                        state[1] = vector.starts[digit] + vector.rank(digit, state[1]);
                    } else {
                        let (digit, next) = vector.quantile_step(state[0]..state[1], &mut state[2]);
                        state[0] = next.start;
                        state[1] = next.end;
                        state[3] = state[3] * 4 + digit;
                    }
                    #[cfg(target_arch = "x86_64")]
                    if let Some(next) = next {
                        // SAFETY: stable partitions keep both endpoints within the next vector.
                        unsafe {
                            std::arch::x86_64::_mm_prefetch::<{ std::arch::x86_64::_MM_HINT_T0 }>(
                                next.blocks.as_ptr().wrapping_add(state[0] / 64).cast(),
                            );
                            if OP != ACCESS {
                                std::arch::x86_64::_mm_prefetch::<{ std::arch::x86_64::_MM_HINT_T0 }>(
                                    next.blocks.as_ptr().wrapping_add(state[1] / 64).cast(),
                                );
                            }
                        }
                    }
                }
            }
            return;
        }
        let first = (matches!(OP, ACCESS | RANK | QUANTILE)
            && self.compress.size().is_power_of_two()) as usize;
        for d in (0..self.bit_length - first).rev() {
            let level = self.level(d);
            for state in &mut states[..count] {
                let (bit, start1) = self.bit_vectors[level].access_rank1(state[0]);
                let start0 = state[0] - start1;
                let end1 = if OP == ACCESS {
                    0
                } else {
                    self.rank1(level, state[1])
                };
                let end0 = if OP == ACCESS { 0 } else { state[1] - end1 };
                let count0 = if OP == ACCESS { 0 } else { end0 - start0 };
                if OP == RANK_LESSTHAN {
                    let bit = (state[2] >> d) & 1 != 0;
                    state[0] =
                        std::hint::select_unpredictable(bit, self.zeros[level] + start1, start0);
                    state[1] = std::hint::select_unpredictable(bit, self.zeros[level] + end1, end0);
                    state[3] += std::hint::select_unpredictable(bit, count0, 0);
                    continue;
                }
                let bit = match OP {
                    ACCESS => bit,
                    RANK => (state[2] >> d) & 1 != 0,
                    _ => state[2] >= count0,
                };
                state[0] = if bit {
                    self.zeros[level] + start1
                } else {
                    start0
                };
                if OP != ACCESS {
                    state[1] = if bit { self.zeros[level] + end1 } else { end0 };
                }
                if OP == ACCESS || OP == QUANTILE {
                    state[3] |= (bit as usize) << d;
                }
                if OP == QUANTILE {
                    state[2] -= if bit { count0 } else { 0 };
                }
            }
        }
    }

    /// get k-th value
    pub fn access(&self, mut k: usize) -> T {
        if !self.quad_vectors.is_empty() {
            let mut index = 0;
            for vector in &self.quad_vectors {
                let (digit, rank) = vector.access_rank(k);
                index = index * 4 + digit;
                k = vector.starts[digit] + rank;
            }
            return self.compress.values()[index].clone();
        }
        let mut idx = 0;
        for d in (0..self.bit_length - self.compress.size().is_power_of_two() as usize).rev() {
            let level = self.level(d);
            let (bit, rank1) = self.bit_vectors[level].access_rank1(k);
            idx |= (bit as usize) << d;
            k = if bit {
                self.zeros[level] + rank1
            } else {
                k - rank1
            };
        }
        self.compress.values()[idx].clone()
    }

    /// Returns the values at `indices` in input order.
    pub fn access_batch(&self, indices: impl IntoIterator<Item = usize>) -> Vec<T> {
        let indices: Vec<_> = indices.into_iter().collect();
        let mut result = Vec::with_capacity(indices.len());
        for indices in indices.chunks(16) {
            let mut states = [[0; 4]; 16];
            for (state, &index) in states.iter_mut().zip(indices) {
                assert!(index < self.len);
                state[0] = index;
            }
            // SAFETY: all input positions were checked and unused lanes are zero.
            unsafe { self.batch::<ACCESS>(&mut states, indices.len()) };
            result.extend(
                states[..indices.len()]
                    .iter()
                    .map(|state| self.compress.values()[state[3]].clone()),
            );
        }
        result
    }

    /// the number of val in range
    pub fn rank(&self, val: T, range: Range<usize>) -> usize {
        match self.compress.index_exact(&val) {
            Some(idx) => self.range_by_index(idx, range).len(),
            None => 0,
        }
    }

    /// Returns the number of exact matches for each `(value, range)` query.
    pub fn rank_batch(&self, queries: impl IntoIterator<Item = (T, Range<usize>)>) -> Vec<usize> {
        let queries: Vec<_> = queries.into_iter().collect();
        let mut result = Vec::with_capacity(queries.len());
        for queries in queries.chunks(16) {
            let mut states = [[0; 4]; 16];
            for (state, (value, range)) in states.iter_mut().zip(queries) {
                assert!(range.start <= range.end && range.end <= self.len);
                if let Some(index) = self.compress.index_exact(value) {
                    *state = [range.start, range.end, index, 0];
                }
            }
            // SAFETY: all query endpoints were checked and unused lanes are zero.
            unsafe { self.batch::<RANK>(&mut states, queries.len()) };
            result.extend(
                states[..queries.len()]
                    .iter()
                    .map(|state| state[1] - state[0]),
            );
        }
        result
    }

    /// index of k-th val
    pub fn select(&self, val: T, k: usize) -> Option<usize> {
        let idx = self.compress.index_exact(&val)?;
        let range = self.range_by_index(idx, 0..self.len);
        if range.len() <= k {
            return None;
        }
        let mut i = range.start + k;
        if !self.quad_vectors.is_empty() {
            for (level, vector) in self.quad_vectors.iter().enumerate().rev() {
                let digit = (idx >> ((self.quad_vectors.len() - level - 1) * 2)) & 3;
                i = vector.select(digit, i - vector.starts[digit]);
            }
            return Some(i);
        }
        for level in (self.compress.size().is_power_of_two() as usize..self.bit_length).rev() {
            if i >= self.zeros[level] {
                i = self.bit_vectors[level]
                    .select1(i - self.zeros[level])
                    .unwrap();
            } else {
                i = self.bit_vectors[level].select0(i).unwrap();
            }
        }
        Some(i)
    }

    /// get k-th smallest value in range
    pub fn quantile(&self, mut range: Range<usize>, mut k: usize) -> T {
        if !self.quad_vectors.is_empty() {
            return self.quad_quantile(range, k, 0, 0);
        }
        let mut idx = 0;
        for d in (0..self.bit_length - self.compress.size().is_power_of_two() as usize).rev() {
            let level = self.level(d);
            let start1 = self.rank1(level, range.start);
            let end1 = self.rank1(level, range.end);
            let start0 = range.start - start1;
            let end0 = range.end - end1;
            let z = end0 - start0;
            let bit = z <= k;
            k -= if bit { z } else { 0 };
            idx |= (bit as usize) << d;
            range.start = if bit {
                self.zeros[level] + start1
            } else {
                start0
            };
            range.end = if bit { self.zeros[level] + end1 } else { end0 };
        }
        self.compress.values()[idx].clone()
    }

    /// The zero-based k-th smallest `value ^ mask` for integer keys, in the
    /// key type's order.
    pub fn quantile_xor(&self, range: Range<usize>, mut k: usize, mask: T) -> T
    where
        T: Copy + BitXor<Output = T>,
    {
        assert!(k < range.len() && range.end <= self.len);
        let values = self.compress.values();
        let (mut l, mut r) = (0, values.len());
        while r - l > 1 {
            let (a, b) = (values[l], values[r - 1]);
            // Comparing the two XORs tests the highest bit on which a and b
            // differ. Using a as the reference also handles the sign bit.
            let side = |v: T| (v ^ a) < (v ^ b);
            let first = side(a);
            let mid = l + values[l..r].partition_point(|&v| side(v) == first);
            let low = side(mask);
            let count = if low {
                self.rank_range_indices(l, mid, range.clone())
            } else {
                self.rank_range_indices(mid, r, range.clone())
            };
            if low == (k < count) {
                r = mid;
            } else {
                l = mid;
            }
            if k >= count {
                k -= count;
            }
        }
        values[l] ^ mask
    }

    #[inline(always)]
    fn quad_quantile(
        &self,
        mut range: Range<usize>,
        mut k: usize,
        level: usize,
        mut index: usize,
    ) -> T {
        for vector in &self.quad_vectors[level..] {
            let (digit, next) = vector.quantile_step(range, &mut k);
            index = index * 4 + digit;
            range = next;
        }
        self.compress.values()[index].clone()
    }

    /// Returns the zero-based order statistic for each `(range, k)` in input order.
    /// Reuses this index across batches. For one batch on a long sequence of
    /// radix-sortable keys, `offline_range_kth_smallest` is faster than building an index.
    pub fn quantile_batch(
        &self,
        queries: impl IntoIterator<Item = (Range<usize>, usize)>,
    ) -> Vec<T> {
        let queries = queries.into_iter();
        if queries.size_hint().1 == Some(1) {
            return queries
                .map(|(range, k)| {
                    assert!(range.end <= self.len && k < range.len());
                    self.quantile(range, k)
                })
                .collect();
        }
        #[cfg(target_arch = "x86_64")]
        if self.len <= 0xff_ffff
            && is_x86_feature_detected!("avx2")
            && is_x86_feature_detected!("popcnt")
        {
            // The faster AVX-512 traversal needs more queries to justify building a rank table.
            let n = self.len;
            let threshold = if self.has_avx512_vpopcntdq {
                (n.div_ceil(3) + 64)
                    .min(n.clamp(16, 49152))
                    .max(n.div_ceil(16))
            } else {
                n.div_ceil(8).min(n.div_ceil(20) + 1024).max(16)
            };
            let mut queries = queries;
            let prefix = if queries.size_hint().0 >= threshold {
                Vec::new()
            } else {
                let prefix: Vec<_> = queries.by_ref().take(threshold).collect();
                if prefix.len() < threshold {
                    return self.quantile_chunks(&prefix);
                }
                prefix
            };
            let (mut states, count) =
                wavelet_matrix_batch::pack(n, prefix.into_iter().chain(queries));
            // SAFETY: features and rank width checked above, pack checks queries.
            unsafe { simd::quantile_avx2(&self.bit_vectors, &self.zeros, &mut states, n) };
            return (0..count)
                .map(|i| self.compress.values()[states[i / 8][3][i % 8] as usize].clone())
                .collect();
        }
        let queries: Vec<_> = queries.collect();
        self.quantile_chunks(&queries)
    }

    /// Returns the requested order statistics of one range. `ranks` must be sorted
    /// in nondecreasing order and every rank must be less than the range length.
    pub fn quantiles_sorted(&self, range: Range<usize>, ranks: &[usize]) -> Vec<T> {
        assert!(range.start <= range.end && range.end <= self.len);
        assert!(ranks.windows(2).all(|pair| pair[0] <= pair[1]));
        assert!(ranks.last().is_none_or(|&k| k < range.len()));
        if ranks.is_empty() {
            return Vec::new();
        }
        if ranks[0] == ranks[ranks.len() - 1] {
            return vec![self.quantile(range, ranks[0]); ranks.len()];
        }
        let use_batch = ranks.len() < 1024;
        #[cfg(target_arch = "x86_64")]
        let use_batch = use_batch || self.has_avx512_vpopcntdq;
        // Sparse requests amortize less of the shared traversal's branching work.
        if use_batch && ranks.len() < self.compress.size().div_ceil(16) {
            return self.quantile_batch(ranks.iter().map(|&k| (range.clone(), k)));
        }
        let mut result = Vec::with_capacity(ranks.len());
        if !self.quad_vectors.is_empty() {
            let mut stack = vec![(range, 0, 0, 0, ranks)];
            while let Some((range, base, index, level, ranks)) = stack.pop() {
                if level == self.quad_vectors.len() {
                    result.extend(std::iter::repeat_n(
                        self.compress.values()[index].clone(),
                        ranks.len(),
                    ));
                    continue;
                }
                if ranks.len() == 1 {
                    result.push(self.quad_quantile(range, ranks[0] - base, level, index));
                    continue;
                }
                let vector = &self.quad_vectors[level];
                let start = vector.ranks(range.start);
                let end = vector.ranks(range.end);
                let mut split = base + range.len();
                let mut requested = ranks.len();
                for digit in (0..4).rev() {
                    split -= end[digit] - start[digit];
                    let boundary = ranks[..requested].partition_point(|&k| k < split);
                    if boundary < requested {
                        stack.push((
                            vector.starts[digit] + start[digit]..vector.starts[digit] + end[digit],
                            split,
                            index * 4 + digit,
                            level + 1,
                            &ranks[boundary..requested],
                        ));
                    }
                    requested = boundary;
                }
            }
            return result;
        }
        let mut stack = vec![(range, 0, 0, self.bit_length, ranks)];
        while let Some((range, base, index, bits, ranks)) = stack.pop() {
            if bits == 0 {
                result.resize(
                    result.len() + ranks.len(),
                    self.compress.values()[index].clone(),
                );
                continue;
            }
            let d = bits - 1;
            let level = self.level(d);
            let start1 = self.rank1(level, range.start);
            let end1 = self.rank1(level, range.end);
            let start0 = range.start - start1;
            let end0 = range.end - end1;
            let split = base + end0 - start0;
            let boundary = ranks.partition_point(|&k| k < split);
            if boundary < ranks.len() {
                stack.push((
                    self.zeros[level] + start1..self.zeros[level] + end1,
                    split,
                    index | (1 << d),
                    d,
                    &ranks[boundary..],
                ));
            }
            if boundary != 0 {
                stack.push((start0..end0, base, index, d, &ranks[..boundary]));
            }
        }
        result
    }

    /// get k-th smallest value out of range
    pub fn quantile_outer(&self, mut range: Range<usize>, mut k: usize) -> T {
        if !self.quad_vectors.is_empty() {
            let mut outer = 0..self.len;
            let mut index = 0;
            for vector in &self.quad_vectors {
                let start = vector.ranks(range.start);
                let end = vector.ranks(range.end);
                let outer_start = vector.ranks(outer.start);
                let outer_end = vector.ranks(outer.end);
                let mut digit = 0;
                while digit < 3 {
                    let count = outer_end[digit] - outer_start[digit] - (end[digit] - start[digit]);
                    if k < count {
                        break;
                    }
                    k -= count;
                    digit += 1;
                }
                index = index * 4 + digit;
                range = vector.starts[digit] + start[digit]..vector.starts[digit] + end[digit];
                outer = vector.starts[digit] + outer_start[digit]
                    ..vector.starts[digit] + outer_end[digit];
            }
            return self.compress.values()[index].clone();
        }
        let mut idx = 0;
        let mut orange = 0..self.len;
        for d in (0..self.bit_length - self.compress.size().is_power_of_two() as usize).rev() {
            let level = self.level(d);
            let range_start1 = self.rank1(level, range.start);
            let range_end1 = self.rank1(level, range.end);
            let outer_start1 = self.rank1(level, orange.start);
            let outer_end1 = self.rank1(level, orange.end);
            let range_start0 = range.start - range_start1;
            let range_end0 = range.end - range_end1;
            let outer_start0 = orange.start - outer_start1;
            let outer_end0 = orange.end - outer_end1;
            let z = (outer_end0 - outer_start0) - (range_end0 - range_start0);
            if z <= k {
                k -= z;
                idx |= 1 << d;
                range.start = self.zeros[level] + range_start1;
                range.end = self.zeros[level] + range_end1;
                orange.start = self.zeros[level] + outer_start1;
                orange.end = self.zeros[level] + outer_end1;
            } else {
                range.start = range_start0;
                range.end = range_end0;
                orange.start = outer_start0;
                orange.end = outer_end0;
            }
        }
        self.compress.values()[idx].clone()
    }

    /// Zero-based order statistic of the concatenated ranges. Use rank
    /// `(len - 1) / 2` or `len / 2` for the lower or upper median.
    pub fn quantile_in_ranges(&self, ranges: &[Range<usize>], k: usize) -> T {
        if let [range] = ranges {
            return self.quantile(range.clone(), k);
        }
        self.select_ranges(ranges, k, |_, _| {}).0
    }

    /// the number of value less than val in range
    pub fn rank_lessthan(&self, val: T, range: Range<usize>) -> usize {
        let index = self.compress.index_lower_bound(&val);
        if index == self.compress.size() {
            return range.len();
        }
        if self.len >= 262144 && !self.quad_vectors.is_empty() {
            self.quad_rank_lessthan_index(index, range, 0)
        } else {
            let bits = usize::BITS as usize
                - self.compress.size().saturating_sub(1).leading_zeros() as usize;
            self.rank_lessthan_index(index, range, bits)
        }
    }

    /// Returns the number of values below each query's threshold.
    pub fn rank_lessthan_batch(
        &self,
        queries: impl IntoIterator<Item = (T, Range<usize>)>,
    ) -> Vec<usize> {
        let queries: Vec<_> = queries.into_iter().collect();
        let mut result = Vec::with_capacity(queries.len());
        for queries in queries.chunks(16) {
            let mut states = [[0; 4]; 16];
            for (state, (value, range)) in states.iter_mut().zip(queries) {
                assert!(range.start <= range.end && range.end <= self.len);
                *state = [
                    range.start,
                    range.end,
                    self.compress.index_lower_bound(value),
                    0,
                ];
            }
            // SAFETY: all query endpoints were checked and unused lanes are zero.
            unsafe { self.batch::<RANK_LESSTHAN>(&mut states, queries.len()) };
            result.extend(states[..queries.len()].iter().map(|state| state[3]));
        }
        result
    }

    fn quad_rank_lessthan_index(
        &self,
        index: usize,
        mut range: Range<usize>,
        start_level: usize,
    ) -> usize {
        let mut result = 0;
        for (level, vector) in self.quad_vectors.iter().enumerate().skip(start_level) {
            let d = (self.quad_vectors.len() - level - 1) * 2;
            if d + 2 <= index.trailing_zeros() as usize {
                break;
            }
            let digit = (index >> d) & 3;
            let ranks = |position: usize| {
                let block = &vector.blocks[position / 64];
                let mask = !(u64::MAX << (position % 64));
                let low = if digit & 1 == 0 { !block.lo } else { block.lo };
                let high = if digit & 2 == 0 { !block.hi } else { block.hi };
                let exact = block.rank[digit] as usize + (low & high & mask).count_ones() as usize;
                let less = match digit {
                    0 => 0,
                    1 => {
                        block.rank[0] as usize
                            + (!(block.lo | block.hi) & mask).count_ones() as usize
                    }
                    2 => {
                        block.rank[0] as usize
                            + block.rank[1] as usize
                            + (!block.hi & mask).count_ones() as usize
                    }
                    _ => position - exact,
                };
                (exact, less)
            };
            let (start, start_less) = ranks(range.start);
            let (end, end_less) = ranks(range.end);
            result += end_less - start_less;
            range = vector.starts[digit] + start..vector.starts[digit] + end;
        }
        result
    }

    fn rank_lessthan_index(&self, idx: usize, mut range: Range<usize>, bits: usize) -> usize {
        let mut res = 0;
        for d in (idx.trailing_zeros() as usize..bits).rev() {
            let level = self.level(d);
            let start1 = self.rank1(level, range.start);
            let end1 = self.rank1(level, range.end);
            let bit = (idx >> d) & 1 != 0;
            let start0 = range.start - start1;
            let end0 = range.end - end1;
            res += if bit { end0 - start0 } else { 0 };
            range.start = if bit {
                self.zeros[level] + start1
            } else {
                start0
            };
            range.end = if bit { self.zeros[level] + end1 } else { end0 };
        }
        res
    }

    /// the number of valrange in range
    pub fn rank_range(&self, valrange: Range<T>, range: Range<usize>) -> usize {
        let lower = self.compress.index_lower_bound(&valrange.start);
        let upper = self.compress.index_lower_bound(&valrange.end);
        self.rank_range_indices(lower, upper, range)
    }

    /// Counts values in `valrange` across the given ranges, including multiplicities.
    pub fn rank_range_in_ranges(&self, valrange: Range<T>, ranges: &[Range<usize>]) -> usize {
        let lower = self.compress.index_lower_bound(&valrange.start);
        let upper = self.compress.index_lower_bound(&valrange.end);
        ranges
            .iter()
            .map(|r| self.rank_range_indices(lower, upper, r.clone()))
            .sum()
    }

    fn rank_range_indices(&self, lower: usize, upper: usize, mut range: Range<usize>) -> usize {
        if lower >= upper {
            return 0;
        }
        if !self.quad_vectors.is_empty() {
            if upper == self.compress.size() {
                return range.len() - self.quad_rank_lessthan_index(lower, range, 0);
            }
            for (level, vector) in self.quad_vectors.iter().enumerate() {
                let d = (self.quad_vectors.len() - level - 1) * 2;
                let low = (lower >> d) & 3;
                let high = (upper >> d) & 3;
                if low == high {
                    range = vector.starts[low] + vector.rank(low, range.start)
                        ..vector.starts[low] + vector.rank(low, range.end);
                    continue;
                }
                let start = vector.ranks(range.start);
                let end = vector.ranks(range.end);
                let count: usize = (low..high).map(|digit| end[digit] - start[digit]).sum();
                return count
                    - self.quad_rank_lessthan_index(
                        lower,
                        vector.starts[low] + start[low]..vector.starts[low] + end[low],
                        level + 1,
                    )
                    + self.quad_rank_lessthan_index(
                        upper,
                        vector.starts[high] + start[high]..vector.starts[high] + end[high],
                        level + 1,
                    );
            }
            return 0;
        }
        for d in (0..self.bit_length).rev() {
            let level = self.level(d);
            let start1 = self.rank1(level, range.start);
            let end1 = self.rank1(level, range.end);
            let zero_range = range.start - start1..range.end - end1;
            let one_range = self.zeros[level] + start1..self.zeros[level] + end1;
            if ((lower ^ upper) >> d) & 1 != 0 {
                return zero_range.len() - self.rank_lessthan_index(lower, zero_range, d)
                    + self.rank_lessthan_index(upper, one_range, d);
            }
            range = if (lower >> d) & 1 != 0 {
                one_range
            } else {
                zero_range
            };
        }
        0
    }

    /// Returns each query's count in a half-open value range.
    pub fn rank_range_batch(
        &self,
        queries: impl IntoIterator<Item = (Range<T>, Range<usize>)>,
    ) -> Vec<usize> {
        let queries: Vec<_> = queries.into_iter().collect();
        let mut result = Vec::with_capacity(queries.len());
        for queries in queries.chunks(8) {
            let mut states = [[0; 4]; 16];
            for (i, (values, range)) in queries.iter().enumerate() {
                assert!(range.start <= range.end && range.end <= self.len);
                let lower = self.compress.index_lower_bound(&values.start);
                let upper = self.compress.index_lower_bound(&values.end);
                if lower < upper {
                    states[i * 2] = [range.start, range.end, lower, 0];
                    states[i * 2 + 1] = [range.start, range.end, upper, 0];
                }
            }
            // SAFETY: all query endpoints were checked and unused lanes are zero.
            unsafe { self.batch::<RANK_LESSTHAN>(&mut states, queries.len() * 2) };
            result.extend(
                states[..queries.len() * 2]
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|pair| pair[1][3] - pair[0][3]),
            );
        }
        result
    }

    pub fn query_less_than<F>(&self, val: T, mut range: Range<usize>, mut f: F)
    where
        F: FnMut(usize, Range<usize>),
    {
        let idx = self.compress.index_lower_bound(&val);
        if !self.quad_vectors.is_empty() {
            if idx == self.compress.size() && idx.is_power_of_two() {
                f(self.bit_length - 1, range);
                return;
            }
            for (level, vector) in self.quad_vectors.iter().enumerate().take(
                self.quad_vectors
                    .len()
                    .saturating_sub(idx.trailing_zeros() as usize / 2),
            ) {
                let d = (self.quad_vectors.len() - level - 1) * 2;
                let digit = (idx >> d) & 3;
                let start = vector.ranks(range.start);
                let end = vector.ranks(range.end);
                if digit & 2 != 0 {
                    f(d + 1, start[0] + start[1]..end[0] + end[1]);
                }
                if digit & 1 != 0 {
                    let zero = digit & 2;
                    f(
                        d,
                        vector.starts[zero] + start[zero]..vector.starts[zero] + end[zero],
                    );
                }
                range = vector.starts[digit] + start[digit]..vector.starts[digit] + end[digit];
            }
            return;
        }
        for d in (idx.trailing_zeros() as usize..self.bit_length).rev() {
            let level = self.level(d);
            let start1 = self.rank1(level, range.start);
            let end1 = self.rank1(level, range.end);
            let start0 = range.start - start1;
            let end0 = range.end - end1;
            if ((idx >> d) & 1) != 0 {
                f(d, start0..end0);
                range.start = self.zeros[level] + start1;
                range.end = self.zeros[level] + end1;
            } else {
                range.start = start0;
                range.end = end0;
            }
        }
    }

    /// Static group folds use prefix sums. For updates use `build_point_add` or `build_point_set`.
    pub fn build_fold<M>(&self, weights: &[M::T]) -> WaveletMatrixFold<'_, T, M>
    where
        M: AbelianGroup,
    {
        assert_eq!(weights.len(), self.len);
        let mut offsets = Vec::with_capacity(self.bit_length);
        let mut prefix = Vec::with_capacity(self.zeros.iter().map(|&zero| zero + 1).sum());
        let mut current: Vec<M::T> = weights.to_vec();
        for level in 0..self.bit_length {
            current = self.reorder(level, current);
            offsets.push(prefix.len());
            let mut acc = M::unit();
            prefix.push(acc.clone());
            for w in &current[..self.zeros[level]] {
                acc = M::operate(&acc, w);
                prefix.push(acc.clone());
            }
        }
        WaveletMatrixFold {
            wavelet_matrix: self,
            prefix,
            offsets,
        }
    }

    /// Point additions in a commutative group. For assignments use `build_point_set`.
    pub fn build_point_add<M>(&self, weights: &[M::T]) -> WaveletMatrixPointAdd<'_, T, M>
    where
        M: AbelianGroup,
    {
        assert_eq!(weights.len(), self.len);
        let mut current = weights.to_vec();
        let mut bits = Vec::with_capacity(self.bit_length);
        for level in 0..self.bit_length {
            current = self.reorder(level, current);
            bits.push(BinaryIndexedTree::from_slice(&current[..self.zeros[level]]));
        }
        WaveletMatrixPointAdd {
            wavelet_matrix: self,
            bits,
        }
    }

    /// Point assignments for any commutative monoid. Uses a segment tree per level.
    pub fn build_point_set<M>(&self, weights: &[M::T]) -> WaveletMatrixPointSet<'_, T, M>
    where
        M: AbelianMonoid,
    {
        assert_eq!(weights.len(), self.len);
        let mut trees = Vec::new();
        for level in 0..self.bit_length {
            let current = trees.last().map_or(weights, SegmentTree::as_slice);
            trees.push(SegmentTree::from_vec(self.reorder(level, current.to_vec())));
        }
        WaveletMatrixPointSet {
            wavelet_matrix: self,
            trees,
        }
    }

    /// Treats each nonnegative weight as the multiplicity of its key.
    /// The total must fit in isize. Folded keys use `Into` as in `fold_smallest`.
    pub fn build_weighted<M>(&self, weights: &[usize]) -> WaveletMatrixWeighted<'_, T, M>
    where
        T: Into<M::T>,
        M: AbelianGroup,
    {
        assert_eq!(weights.len(), self.len);
        let entries: Vec<_> = self
            .access_batch(0..self.len)
            .into_iter()
            .zip(weights)
            .map(|(key, &w)| (isize::try_from(w).unwrap(), M::pow(key.into(), w)))
            .collect();
        WaveletMatrixWeighted {
            root: BinaryIndexedTree::from_slice(&entries),
            layers: self.build_point_add(&entries),
        }
    }

    fn child(&self, level: usize, index: usize) -> usize {
        let (bit, rank) = self.bit_vectors[level].access_rank1(index);
        if bit {
            self.zeros[level] + rank
        } else {
            index - rank
        }
    }

    fn split(&self, level: usize, range: Range<usize>) -> [Range<usize>; 2] {
        let l = self.rank1(level, range.start);
        let r = self.rank1(level, range.end);
        let zeros = self.zeros[level];
        [range.start - l..range.end - r, zeros + l..zeros + r]
    }

    fn quantile_chunks(&self, queries: &[(Range<usize>, usize)]) -> Vec<T> {
        let mut result = Vec::with_capacity(queries.len());
        for queries in queries.chunks(16) {
            let mut states = [[0; 4]; 16];
            for (state, (range, k)) in states.iter_mut().zip(queries) {
                assert!(range.start <= range.end && range.end <= self.len && *k < range.len());
                *state = [range.start, range.end, *k, 0];
            }
            if let [(range, k)] = queries {
                result.push(self.quantile(range.clone(), *k));
                continue;
            }
            // SAFETY: all query endpoints and ranks were checked and unused lanes are zero.
            unsafe { self.batch::<QUANTILE>(&mut states, queries.len()) };
            result.extend(
                states[..queries.len()]
                    .iter()
                    .map(|state| self.compress.values()[state[3]].clone()),
            );
        }
        result
    }

    fn select_ranges(
        &self,
        ranges: &[Range<usize>],
        mut k: usize,
        mut skip: impl FnMut(usize, Range<usize>),
    ) -> (T, usize) {
        let mut active: Vec<_> = ranges.iter().map(|r| (r.clone(), 0..0)).collect();
        let mut index = 0;
        for (level, &zeros) in self.zeros.iter().enumerate() {
            let mut count = 0;
            for (range, low) in &mut active {
                low.start = range.start - self.rank1(level, range.start);
                low.end = range.end - self.rank1(level, range.end);
                count += low.len();
            }
            let high = k >= count;
            index = index * 2 + high as usize;
            if high {
                k -= count;
            }
            active.retain_mut(|(range, low)| {
                if high {
                    if low.start < low.end {
                        skip(level, low.clone());
                    }
                    range.start = zeros + (range.start - low.start);
                    range.end = zeros + (range.end - low.end);
                } else {
                    *range = low.clone();
                }
                range.start < range.end
            });
        }
        (self.compress.values()[index].clone(), k)
    }
}

pub struct WaveletMatrixPointAdd<'a, T, M>
where
    T: Ord + Clone,
    M: AbelianGroup,
{
    wavelet_matrix: &'a WaveletMatrix<T>,
    bits: Vec<BinaryIndexedTree<M>>,
}

impl<'a, T, M> WaveletMatrixPointAdd<'a, T, M>
where
    T: Ord + Clone,
    M: AbelianGroup,
{
    pub fn update(&mut self, mut index: usize, value: M::T) {
        assert!(index < self.wavelet_matrix.len);
        for d in (0..self.wavelet_matrix.bit_length).rev() {
            let level = self.wavelet_matrix.level(d);
            let (bit, rank1) = self.wavelet_matrix.bit_vectors[level].access_rank1(index);
            if bit {
                index = self.wavelet_matrix.zeros[level] + rank1;
            } else {
                index -= rank1;
                self.bits[level].update(index, value.clone());
            }
        }
    }

    pub fn fold_lessthan(&self, value: T, range: Range<usize>) -> M::T {
        let mut result = M::unit();
        self.wavelet_matrix
            .query_less_than(value, range, |d, range| {
                M::operate_assign(
                    &mut result,
                    &self.bits[self.wavelet_matrix.level(d)].fold_abelian(range.start, range.end),
                );
            });
        result
    }

    pub fn fold_range(&self, values: Range<T>, range: Range<usize>) -> M::T {
        let lower = self
            .wavelet_matrix
            .compress
            .index_lower_bound(&values.start);
        let upper = self.wavelet_matrix.compress.index_lower_bound(&values.end);
        if lower >= upper {
            return M::unit();
        }
        let mut range = range;
        for d in (0..self.wavelet_matrix.bit_length).rev() {
            let level = self.wavelet_matrix.level(d);
            let start1 = self.wavelet_matrix.bit_vectors[level].rank1(range.start);
            let end1 = self.wavelet_matrix.bit_vectors[level].rank1(range.end);
            let start0 = range.start - start1;
            let end0 = range.end - end1;
            if ((lower >> d) & 1) == ((upper >> d) & 1) {
                if ((lower >> d) & 1) == 0 {
                    range = start0..end0;
                } else {
                    range = self.wavelet_matrix.zeros[level] + start1
                        ..self.wavelet_matrix.zeros[level] + end1;
                }
                continue;
            }
            let zero_range = start0..end0;
            let one_range =
                self.wavelet_matrix.zeros[level] + start1..self.wavelet_matrix.zeros[level] + end1;
            let lower_sum = self.fold_lessthan_index(lower, zero_range.clone(), d);
            let upper_sum = self.fold_lessthan_index(upper, one_range, d);
            let zero_sum = self.bits[level].fold_abelian(zero_range.start, zero_range.end);
            let mut result = M::rinv_operate(&zero_sum, &lower_sum);
            M::operate_assign(&mut result, &upper_sum);
            return result;
        }
        M::unit()
    }

    fn fold_lessthan_index(&self, idx: usize, mut range: Range<usize>, bits: usize) -> M::T {
        let mut result = M::unit();
        for d in (idx.trailing_zeros() as usize..bits).rev() {
            let level = self.wavelet_matrix.level(d);
            let start1 = self.wavelet_matrix.bit_vectors[level].rank1(range.start);
            let end1 = self.wavelet_matrix.bit_vectors[level].rank1(range.end);
            let start0 = range.start - start1;
            let end0 = range.end - end1;
            if ((idx >> d) & 1) != 0 {
                M::operate_assign(&mut result, &self.bits[level].fold_abelian(start0, end0));
                range.start = self.wavelet_matrix.zeros[level] + start1;
                range.end = self.wavelet_matrix.zeros[level] + end1;
            } else {
                range.start = start0;
                range.end = end0;
            }
        }
        result
    }
}

/// Assigns or combines weights in a commutative monoid, with one fixed key per
/// position. For additions in a group, `WaveletMatrixPointAdd` uses less space.
/// `CompressedSegmentTree2d` accepts arbitrary points but only accumulates updates.
pub struct WaveletMatrixPointSet<'a, T, M>
where
    M: AbelianMonoid,
{
    wavelet_matrix: &'a WaveletMatrix<T>,
    trees: Vec<SegmentTree<M>>,
}

impl<T, M> WaveletMatrixPointSet<'_, T, M>
where
    T: Ord + Clone,
    M: AbelianMonoid,
{
    pub fn set(&mut self, mut index: usize, value: M::T) {
        let wm = self.wavelet_matrix;
        assert!(index < wm.len);
        for (level, tree) in self.trees.iter_mut().enumerate() {
            index = wm.child(level, index);
            tree.set(index, value.clone());
        }
    }

    pub fn update(&mut self, index: usize, value: M::T) {
        self.set(index, M::operate(&self.get(index), &value));
    }

    pub fn get(&self, index: usize) -> M::T {
        let wm = self.wavelet_matrix;
        assert!(index < wm.len);
        self.trees[0].get(wm.child(0, index))
    }

    pub fn fold_lessthan(&self, value: T, range: Range<usize>) -> M::T {
        let mut result = M::unit();
        let wm = self.wavelet_matrix;
        wm.query_less_than(value, range, |d, r| {
            M::operate_assign(&mut result, &self.trees[wm.level(d)].fold(r));
        });
        result
    }

    pub fn fold_range(&self, values: Range<T>, range: Range<usize>) -> M::T {
        let wm = self.wavelet_matrix;
        let l = wm.compress.index_lower_bound(&values.start);
        let r = wm.compress.index_lower_bound(&values.end);
        if l >= r {
            return M::unit();
        }
        self.fold_blocks(l..r, range, 0)
    }

    fn fold_blocks(&self, keys: Range<usize>, range: Range<usize>, level: usize) -> M::T {
        let wm = self.wavelet_matrix;
        let half = 1 << (wm.bit_length - level - 1);
        let [low, high] = wm.split(level, range);
        let child = |keys: Range<usize>, positions: Range<usize>| {
            if keys.is_empty() || positions.is_empty() {
                M::unit()
            } else if keys.len() == half {
                self.trees[level].fold(positions)
            } else {
                self.fold_blocks(keys, positions, level + 1)
            }
        };
        let left = child(keys.start..keys.end.min(half), low);
        let right = child(
            keys.start.saturating_sub(half)..keys.end.saturating_sub(half),
            high,
        );
        M::operate(&left, &right)
    }
}

/// Dynamic multiplicities on fixed keys. Ranks count copies, starting at zero.
/// Folding copies requires a commutative group. For independent weights in a
/// commutative monoid, use `WaveletMatrixPointSet`.
pub struct WaveletMatrixWeighted<'a, T, M>
where
    T: Ord + Clone,
    M: AbelianGroup,
{
    root: BinaryIndexedTree<CountAndFold<M>>,
    layers: WaveletMatrixPointAdd<'a, T, CountAndFold<M>>,
}

impl<T, M> WaveletMatrixWeighted<'_, T, M>
where
    T: Ord + Clone,
    M: AbelianGroup,
{
    pub fn get(&self, index: usize) -> usize {
        self.root.get(index).0 as usize
    }

    pub fn set(&mut self, index: usize, weight: usize)
    where
        T: Into<M::T>,
    {
        self.update(
            index,
            isize::try_from(weight).unwrap() - self.root.get(index).0,
        );
    }

    /// Adds a signed change. The resulting multiplicity must be nonnegative.
    pub fn update(&mut self, index: usize, delta: isize)
    where
        T: Into<M::T>,
    {
        let key = self.layers.wavelet_matrix.access(index);
        let change = (delta, M::signed_pow(key.into(), delta));
        self.root.update(index, change.clone());
        self.layers.update(index, change);
    }

    /// Returns the number of copies and their aggregate in the position range.
    pub fn fold_with_count(&self, range: Range<usize>) -> (usize, M::T) {
        let (n, sum) = self.root.fold_abelian(range.start, range.end);
        (n as usize, sum)
    }

    pub fn fold_lessthan_with_count(&self, value: T, range: Range<usize>) -> (usize, M::T) {
        let (n, sum) = self.layers.fold_lessthan(value, range);
        (n as usize, sum)
    }

    pub fn fold_range_with_count(&self, values: Range<T>, range: Range<usize>) -> (usize, M::T) {
        let (n, sum) = self.layers.fold_range(values, range);
        (n as usize, sum)
    }

    pub fn quantile(&self, range: Range<usize>, k: usize) -> T {
        self.select(range, k).0
    }

    pub fn quantile_largest(&self, range: Range<usize>, k: usize) -> T {
        let count = self.fold_with_count(range.clone()).0;
        self.quantile(range, count - 1 - k)
    }

    /// Largest present key strictly below `value`.
    pub fn prev(&self, value: T, range: Range<usize>) -> Option<T> {
        let count = self.fold_lessthan_with_count(value, range.clone()).0;
        (count > 0).then(|| self.quantile(range, count - 1))
    }

    /// Smallest present key at least `value`.
    pub fn next(&self, value: T, range: Range<usize>) -> Option<T> {
        let count = self.fold_lessthan_with_count(value, range.clone()).0;
        let total = self.fold_with_count(range.clone()).0;
        (count < total).then(|| self.quantile(range, count))
    }

    pub fn fold_smallest(&self, range: Range<usize>, k: usize) -> M::T
    where
        T: Into<M::T>,
    {
        if k == 0 {
            return M::unit();
        }
        let (value, sum, remaining) = self.select(range, k - 1);
        M::operate(&sum, &M::pow(value.into(), remaining + 1))
    }

    pub fn fold_largest(&self, range: Range<usize>, k: usize) -> M::T
    where
        T: Into<M::T>,
    {
        let (n, total) = self.fold_with_count(range.clone());
        M::rinv_operate(&total, &self.fold_smallest(range, n - k))
    }

    fn select(&self, mut range: Range<usize>, mut k: usize) -> (T, M::T, usize) {
        let wm = self.layers.wavelet_matrix;
        let mut index = 0;
        let mut sum = M::unit();
        for (level, bit) in self.layers.bits.iter().enumerate() {
            let [low, high] = wm.split(level, range);
            let (count, part) = bit.fold_abelian(low.start, low.end);
            index *= 2;
            if k < count as usize {
                range = low;
            } else {
                k -= count as usize;
                M::operate_assign(&mut sum, &part);
                index += 1;
                range = high;
            }
        }
        (wm.compress.values()[index].clone(), sum, k)
    }
}

type CountAndFold<M> = (AdditiveOperation<isize>, M);

#[derive(Debug, Clone)]
pub struct WaveletMatrixFold<'a, T, M>
where
    T: Ord + Clone,
    M: AbelianGroup,
{
    wavelet_matrix: &'a WaveletMatrix<T>,
    prefix: Vec<M::T>,
    offsets: Vec<usize>,
}

impl<'a, T, M> WaveletMatrixFold<'a, T, M>
where
    T: Ord + Clone,
    M: AbelianGroup,
{
    pub fn fold_lessthan(&self, val: T, range: Range<usize>) -> M::T {
        self.fold_lessthan_with_count(val, range).1
    }

    pub fn fold_lessthan_with_count(&self, val: T, range: Range<usize>) -> (usize, M::T) {
        debug_assert!(range.end <= self.wavelet_matrix.len);
        let [result] = self.fold_lessthan_indices_with_count(
            [self.wavelet_matrix.compress.index_lower_bound(&val)],
            [range],
            self.wavelet_matrix.bit_length,
        );
        result
    }

    pub fn fold_range(&self, valrange: Range<T>, range: Range<usize>) -> M::T {
        self.fold_range_with_count(valrange, range).1
    }

    pub fn fold_range_with_count(
        &self,
        valrange: Range<T>,
        mut range: Range<usize>,
    ) -> (usize, M::T) {
        debug_assert!(range.end <= self.wavelet_matrix.len);
        let lower = self
            .wavelet_matrix
            .compress
            .index_lower_bound(&valrange.start);
        let upper = self
            .wavelet_matrix
            .compress
            .index_lower_bound(&valrange.end);
        if lower >= upper {
            return (0, M::unit());
        }
        for d in (0..self.wavelet_matrix.bit_length).rev() {
            let level = self.wavelet_matrix.level(d);
            let start1 = self.wavelet_matrix.bit_vectors[level].rank1(range.start);
            let end1 = self.wavelet_matrix.bit_vectors[level].rank1(range.end);
            let start0 = range.start - start1;
            let end0 = range.end - end1;
            if ((lower >> d) & 1) == ((upper >> d) & 1) {
                if ((lower >> d) & 1) == 0 {
                    range = start0..end0;
                } else {
                    range = self.wavelet_matrix.zeros[level] + start1
                        ..self.wavelet_matrix.zeros[level] + end1;
                }
                continue;
            }
            let zero_range = start0..end0;
            let one_range =
                self.wavelet_matrix.zeros[level] + start1..self.wavelet_matrix.zeros[level] + end1;
            let [(lower_count, lower_sum), (upper_count, upper_sum)] = self
                .fold_lessthan_indices_with_count(
                    [lower, upper],
                    [zero_range.clone(), one_range],
                    d,
                );
            let zero_sum = self.range_sum(level, zero_range.clone());
            return (
                zero_range.len() - lower_count + upper_count,
                M::operate(&M::rinv_operate(&zero_sum, &lower_sum), &upper_sum),
            );
        }
        (0, M::unit())
    }

    /// Folds the `k` smallest values in the range, counting duplicates.
    /// Build with each key converted to its own weight via `Into`.
    /// Keys that compare equal must convert to the same weight.
    pub fn fold_smallest(&self, mut range: Range<usize>, mut k: usize) -> M::T
    where
        T: Into<M::T>,
    {
        let mut result = M::unit();
        if k == 0 {
            return result;
        }
        let wm = self.wavelet_matrix;
        let mut index = 0;
        for (level, &zeros) in wm.zeros.iter().enumerate() {
            let left = wm.rank1(level, range.start);
            let right = wm.rank1(level, range.end);
            let low = range.start - left..range.end - right;
            index *= 2;
            if k < low.len() {
                range = low;
            } else {
                k -= low.len();
                M::operate_assign(&mut result, &self.range_sum(level, low));
                if k == 0 {
                    return result;
                }
                index += 1;
                range = zeros + left..zeros + right;
            }
        }
        let value = wm.compress.values()[index].clone();
        M::operate(&result, &M::pow(value.into(), k))
    }

    /// As in `fold_smallest`, starting with the largest values.
    pub fn fold_largest(&self, range: Range<usize>, k: usize) -> M::T
    where
        T: Into<M::T>,
    {
        let n = range.len();
        M::rinv_operate(
            &self.fold_smallest(range.clone(), n),
            &self.fold_smallest(range, n - k),
        )
    }

    /// Largest k for which `pred(fold_smallest(range, k))` holds. The predicate
    /// must accept the identity and stay false once it fails.
    pub fn partition_point_smallest_acc<P>(&self, mut range: Range<usize>, mut pred: P) -> usize
    where
        T: Into<M::T>,
        P: FnMut(&M::T) -> bool,
    {
        let wm = self.wavelet_matrix;
        let mut acc = M::unit();
        let (mut taken, mut index) = (0, 0);
        for level in 0..wm.bit_vectors.len() {
            let [low, high] = wm.split(level, range);
            let candidate = M::operate(&acc, &self.range_sum(level, low.clone()));
            index *= 2;
            if pred(&candidate) {
                taken += low.len();
                acc = candidate;
                index += 1;
                range = high;
            } else {
                range = low;
            }
        }
        if !range.is_empty() {
            let value = wm.compress.values()[index].clone().into();
            taken += Self::copies(range.len(), value, &mut acc, &mut pred);
        }
        taken
    }

    /// As in `partition_point_smallest_acc`, using `fold_largest`.
    pub fn partition_point_largest_acc<P>(&self, range: Range<usize>, mut pred: P) -> usize
    where
        T: Into<M::T>,
        P: FnMut(&M::T) -> bool,
    {
        let n = range.len();
        let total = self.fold_smallest(range.clone(), n);
        if pred(&total) {
            return n;
        }
        // The longest failing prefix of removed keys leaves one too many.
        n - 1 - self.partition_point_smallest_acc(range, |s| !pred(&M::rinv_operate(&total, s)))
    }

    /// As in `fold_smallest`, for the concatenated ranges.
    pub fn fold_smallest_in_ranges(&self, ranges: &[Range<usize>], k: usize) -> M::T
    where
        T: Into<M::T>,
    {
        if let [range] = ranges {
            return self.fold_smallest(range.clone(), k);
        }
        let mut result = M::unit();
        if k == 0 {
            return result;
        }
        let (value, rank) = self
            .wavelet_matrix
            .select_ranges(ranges, k - 1, |level, r| {
                M::operate_assign(&mut result, &self.range_sum(level, r));
            });
        M::operate(&result, &M::pow(value.into(), rank + 1))
    }

    fn copies(n: usize, x: M::T, acc: &mut M::T, pred: &mut impl FnMut(&M::T) -> bool) -> usize {
        let k = if n >= 2 {
            2 * Self::copies(n / 2, M::operate(&x, &x), acc, pred)
        } else {
            0
        };
        if k < n {
            let candidate = M::operate(acc, &x);
            if pred(&candidate) {
                *acc = candidate;
                return k + 1;
            }
        }
        k
    }

    #[inline]
    fn range_sum(&self, level: usize, range: Range<usize>) -> M::T {
        let offset = self.offsets[level];
        M::rinv_operate(
            &self.prefix[offset + range.end],
            &self.prefix[offset + range.start],
        )
    }

    fn fold_lessthan_indices_with_count<const N: usize>(
        &self,
        indices: [usize; N],
        mut ranges: [Range<usize>; N],
        bits: usize,
    ) -> [(usize, M::T); N] {
        let mut results = std::array::from_fn(|_| (0, M::unit()));
        let last = indices
            .iter()
            .map(|index| index.trailing_zeros() as usize)
            .min()
            .unwrap_or(bits);
        for d in (last..bits).rev() {
            let level = self.wavelet_matrix.level(d);
            for ((&index, range), (count, sum)) in indices.iter().zip(&mut ranges).zip(&mut results)
            {
                let start1 = self.wavelet_matrix.bit_vectors[level].rank1(range.start);
                let end1 = self.wavelet_matrix.bit_vectors[level].rank1(range.end);
                let start0 = range.start - start1;
                let end0 = range.end - end1;
                if ((index >> d) & 1) != 0 {
                    *count += end0 - start0;
                    M::operate_assign(sum, &self.range_sum(level, start0..end0));
                    range.start = self.wavelet_matrix.zeros[level] + start1;
                    range.end = self.wavelet_matrix.zeros[level] + end1;
                } else {
                    range.start = start0;
                    range.end = end0;
                }
            }
        }
        results
    }

    /// Folds the weights below each query's threshold, traversing the queries together.
    pub fn fold_lessthan_batch(
        &self,
        queries: impl IntoIterator<Item = (T, Range<usize>)>,
    ) -> Vec<M::T> {
        self.fold_lessthan_batch_map(queries, |(_, sum)| sum)
    }

    /// Returns the count and aggregate below each query's threshold, in input order.
    pub fn fold_lessthan_batch_with_count(
        &self,
        queries: impl IntoIterator<Item = (T, Range<usize>)>,
    ) -> Vec<(usize, M::T)> {
        self.fold_lessthan_batch_map(queries, |result| result)
    }

    fn fold_lessthan_batch_map<U>(
        &self,
        queries: impl IntoIterator<Item = (T, Range<usize>)>,
        mut project: impl FnMut((usize, M::T)) -> U,
    ) -> Vec<U> {
        let queries: Vec<_> = queries.into_iter().collect();
        let mut result = Vec::with_capacity(queries.len());
        for queries in queries.chunks(16) {
            let mut indices = [0; 16];
            let mut ranges = std::array::from_fn(|_| 0..0);
            for (i, (value, range)) in queries.iter().enumerate() {
                assert!(range.start <= range.end && range.end <= self.wavelet_matrix.len);
                indices[i] = self.wavelet_matrix.compress.index_lower_bound(value);
                ranges[i] = range.clone();
            }
            result.extend(
                self.fold_lessthan_indices_with_count(
                    indices,
                    ranges,
                    self.wavelet_matrix.bit_length,
                )
                .into_iter()
                .take(queries.len())
                .map(&mut project),
            );
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::{Xorshift, testutil::sequence_cases};

    #[test]
    fn test_wavelet_matrix() {
        let mut rng = Xorshift::default();
        let mut lengths: Vec<usize> = vec![
            0, 1, 2, 3, 7, 8, 15, 16, 17, 63, 64, 65, 127, 128, 129, 255, 256, 257, 1000, 262144,
            1048577,
        ];
        lengths.extend((0..32).map(|_| rng.random(0usize..1024)));
        for n in lengths {
            let sigma: i64 = if n > 1024 { 4095 } else { rng.random(1..65) };
            let values: Vec<_> = (0..n).map(|_| rng.random(0..sigma) * 2).collect();
            let ranks: Vec<_> = (0..33)
                .map(|i| {
                    let left: usize = rng.random(0..=n);
                    let right = rng.random(left..=(left + 257).min(n));
                    let range = if i == 0 { 0..n } else { left..right };
                    (rng.random(-1..=sigma * 2), range)
                })
                .collect();
            let counts: Vec<_> = ranks
                .iter()
                .map(|(v, r)| values[r.clone()].iter().filter(|&x| x == v).count())
                .collect();
            let less: Vec<_> = ranks
                .iter()
                .map(|(v, r)| values[r.clone()].iter().filter(|&x| x < v).count())
                .collect();
            let mut positions = vec![Vec::new(); (2 * sigma + 2) as usize];
            for (i, &v) in values.iter().enumerate() {
                positions[(v + 1) as usize].push(i);
            }
            let ranges: Vec<_> = ranks
                .iter()
                .map(|(v, r)| (*v..*v + rng.random(0..=sigma), r.clone()))
                .collect();
            let range_counts: Vec<_> = ranges
                .iter()
                .map(|(v, r)| values[r.clone()].iter().filter(|x| v.contains(x)).count())
                .collect();
            let indices: Vec<_> = (0..33)
                .filter(|_| n != 0)
                .map(|_| rng.random(0..n))
                .collect();
            let queries: Vec<_> = indices
                .iter()
                .enumerate()
                .map(|(i, &left)| {
                    let right = rng.random(left + 1..=(left + 257).min(n));
                    let range = match i {
                        0 => 0..n,
                        1 => 0..n.min(257),
                        2 => n.saturating_sub(257)..n,
                        _ => left..right,
                    };
                    let k = match i % 4 {
                        1 => 0,
                        2 => range.len() - 1,
                        _ => rng.random(0..range.len()),
                    };
                    (range, k)
                })
                .collect();
            let expected: Vec<_> = queries
                .iter()
                .map(|(r, k)| *values[r.clone()].to_vec().select_nth_unstable(*k).1)
                .collect();
            let sorted: Vec<_> = positions.iter().flatten().map(|&i| values[i]).collect();
            let mut sorted_ranks: Vec<_> = indices.iter().map(|_| rng.random(0..n)).collect();
            sorted_ranks.sort_unstable();
            let mut wm = WaveletMatrix::new(values.clone());
            let avx2 = n.div_ceil(8).min(n.div_ceil(20) + 1024).max(16);
            let avx512 = (n.div_ceil(3) + 64)
                .min(n.clamp(16, 49152))
                .max(n.div_ceil(16));
            let mut thresholds = vec![avx2, avx512];
            thresholds.dedup();
            let radius = usize::from(n <= 262144);
            for count in thresholds.into_iter().flat_map(|t| t - radius..=t + radius) {
                let mut batch = queries.iter().cloned().cycle().take(count);
                let repeated: Vec<_> = expected.iter().copied().cycle().take(count).collect();
                assert_eq!(
                    wm.quantile_batch(std::iter::from_fn(|| batch.next())),
                    repeated
                );
            }
            for binary_only in [false, true] {
                if binary_only {
                    wm.quad_vectors.clear();
                }
                for_each_backend(&mut wm, |wm| {
                    for (i, (value, range)) in ranks.iter().enumerate() {
                        let positions = &positions[(*value + 1) as usize];
                        assert_eq!(wm.rank(*value, range.clone()), counts[i]);
                        assert_eq!(wm.rank_lessthan(*value, range.clone()), less[i]);
                        assert_eq!(
                            wm.rank_range(ranges[i].0.clone(), range.clone()),
                            range_counts[i]
                        );
                        let k = rng.random(0..=positions.len());
                        assert_eq!(wm.select(*value, k), positions.get(k).copied());
                        assert_eq!(wm.select(*value, positions.len()), None);
                    }
                    for (&index, ((range, k), &value)) in
                        indices.iter().zip(queries.iter().zip(&expected))
                    {
                        assert_eq!(wm.access(index), values[index]);
                        assert_eq!(wm.quantile(range.clone(), *k), value);
                    }
                    for q in 0..=ranks.len() {
                        assert_eq!(wm.rank_batch(ranks[..q].iter().cloned()), counts[..q]);
                        assert_eq!(
                            wm.rank_lessthan_batch(ranks[..q].iter().cloned()),
                            less[..q]
                        );
                        assert_eq!(
                            wm.rank_range_batch(ranges[..q].iter().cloned()),
                            range_counts[..q]
                        );
                    }
                    for q in 0..=queries.len() {
                        assert_eq!(
                            wm.access_batch(indices[..q].iter().copied()),
                            indices[..q].iter().map(|&i| values[i]).collect::<Vec<_>>()
                        );
                        assert_eq!(
                            wm.quantile_batch(queries[..q].iter().cloned()),
                            expected[..q]
                        );
                        assert_eq!(
                            wm.quantiles_sorted(0..n, &sorted_ranks[..q]),
                            sorted_ranks[..q]
                                .iter()
                                .map(|&k| sorted[k])
                                .collect::<Vec<_>>()
                        );
                    }
                    if let Some((range, _)) = queries.last() {
                        let mut sorted = values[range.clone()].to_vec();
                        sorted.sort_unstable();
                        let mut ranks: Vec<_> =
                            (0..33).map(|_| rng.random(0..sorted.len())).collect();
                        ranks.sort_unstable();
                        assert_eq!(
                            wm.quantiles_sorted(range.clone(), &ranks),
                            ranks.iter().map(|&k| sorted[k]).collect::<Vec<_>>()
                        );
                        let mut outside = values.clone();
                        outside.drain(range.clone());
                        if !outside.is_empty() {
                            let k = rng.random(0..outside.len());
                            let expected = *outside.select_nth_unstable(k).1;
                            assert_eq!(wm.quantile_outer(range.clone(), k), expected);
                        }
                    }
                });
            }
        }
    }

    #[test]
    fn test_wavelet_matrix_fold() {
        use crate::algebra::{Associative, Commutative, Invertible, Magma, Unital};
        use std::cmp::Reverse;

        enum Sum {}
        impl Magma for Sum {
            type T = Box<i64>;
            fn operate(a: &Self::T, b: &Self::T) -> Self::T {
                Box::new(**a + **b)
            }
        }
        impl Unital for Sum {
            fn unit() -> Self::T {
                Box::new(0)
            }
        }
        impl Associative for Sum {}
        impl Commutative for Sum {}
        impl Invertible for Sum {
            fn inverse(a: &Self::T) -> Self::T {
                Box::new(-**a)
            }
        }

        let mut rng = Xorshift::default();
        for n in 0..=65 {
            let sigma: i64 = rng.random(1..=16);
            let values: Vec<_> = (0..n)
                .map(|_| Box::new(rng.random(-sigma..=sigma)))
                .collect();
            let weights: Vec<_> = (0..n).map(|_| Box::new(rng.random(-100..=100))).collect();
            let mut dictionary = values.clone();
            dictionary.sort_unstable();
            dictionary.dedup();
            let height = usize::BITS as usize - dictionary.len().leading_zeros() as usize;
            let levels: Vec<Vec<_>> = (0..height)
                .map(|d| {
                    let mut order: Vec<_> = (0..n).collect();
                    // Each lower bit takes precedence over the previously partitioned higher bits.
                    order.sort_by_key(|&i| {
                        (dictionary.binary_search(&values[i]).unwrap() >> d).reverse_bits()
                    });
                    order
                })
                .collect();
            let mut expected = Vec::new();
            for (d, order) in levels.iter().enumerate() {
                for (position, &i) in order.iter().enumerate() {
                    expected.push((i, Reverse(d), position, values[i].clone()));
                }
            }
            expected.sort_by_key(|&(i, d, _, _)| (i, d));
            let mut callbacks = Vec::new();
            let original = WaveletMatrix::new_with_init(values.clone(), |d, i, value| {
                callbacks.push((d, i, value))
            });
            assert_eq!(
                callbacks,
                expected
                    .into_iter()
                    .map(|(_, Reverse(d), i, value)| (d, i, value))
                    .collect::<Vec<_>>()
            );
            let queries: Vec<_> = (0..33)
                .map(|i| {
                    if i == 0 {
                        return (Box::new(-sigma - 1)..Box::new(sigma + 1), 0..n);
                    }
                    let left = rng.random(0..=n);
                    let right = rng.random(left..=n);
                    let lower = rng.random(-sigma - 1..=sigma + 1);
                    let upper = rng.random(lower..=sigma + 1);
                    (Box::new(lower)..Box::new(upper), left..right)
                })
                .collect();
            for binary_only in [false, true] {
                let mut wm = original.clone();
                if binary_only {
                    wm.quad_vectors.clear();
                }
                for_each_backend(&mut wm, |wm| {
                    let fold = wm.build_fold::<Sum>(&weights);
                    let mut dynamic = wm.build_point_add::<Sum>(&weights);
                    let mut updated = weights.clone();
                    let mut less_sums = Vec::new();
                    let mut less_counts_and_sums = Vec::new();
                    for (step, (bounds, range)) in queries.iter().enumerate() {
                        if n != 0 {
                            let i = if step == 0 { n - 1 } else { rng.random(0..n) };
                            let delta = rng.random(-100..=100);
                            dynamic.update(i, Box::new(delta));
                            *updated[i] += delta;
                        }
                        let selected: Vec<_> = range
                            .clone()
                            .filter(|&i| bounds.contains(&values[i]))
                            .collect();
                        let sum: i64 = selected.iter().map(|&i| *weights[i]).sum();
                        let updated_sum: i64 = selected.iter().map(|&i| *updated[i]).sum();
                        assert_eq!(*fold.fold_range(bounds.clone(), range.clone()), sum);
                        assert_eq!(
                            fold.fold_range_with_count(bounds.clone(), range.clone()),
                            (selected.len(), Box::new(sum))
                        );
                        assert_eq!(
                            *dynamic.fold_range(bounds.clone(), range.clone()),
                            updated_sum
                        );
                        let selected: Vec<_> =
                            range.clone().filter(|&i| values[i] < bounds.end).collect();
                        let sum: i64 = selected.iter().map(|&i| *weights[i]).sum();
                        let updated_sum: i64 = selected.iter().map(|&i| *updated[i]).sum();
                        assert_eq!(*fold.fold_lessthan(bounds.end.clone(), range.clone()), sum);
                        assert_eq!(
                            fold.fold_lessthan_with_count(bounds.end.clone(), range.clone()),
                            (selected.len(), Box::new(sum))
                        );
                        assert_eq!(
                            *dynamic.fold_lessthan(bounds.end.clone(), range.clone()),
                            updated_sum
                        );
                        less_sums.push(Box::new(sum));
                        less_counts_and_sums.push((selected.len(), Box::new(sum)));
                        let mut actual = Vec::new();
                        let mut dimensions = Vec::new();
                        wm.query_less_than(bounds.end.clone(), range.clone(), |d, r| {
                            dimensions.push(d);
                            actual.extend_from_slice(&levels[d][r]);
                        });
                        actual.sort_unstable();
                        assert_eq!(actual, selected);
                        let bound = dictionary.partition_point(|v| v < &bounds.end);
                        assert_eq!(
                            dimensions,
                            (0..height)
                                .rev()
                                .filter(|&d| (bound >> d) & 1 != 0)
                                .collect::<Vec<_>>()
                        );
                    }
                    for q in 0..=queries.len() {
                        assert_eq!(
                            fold.fold_lessthan_batch(
                                queries[..q].iter().map(|(v, r)| (v.end.clone(), r.clone()))
                            ),
                            less_sums[..q]
                        );
                        assert_eq!(
                            fold.fold_lessthan_batch_with_count(
                                queries[..q].iter().map(|(v, r)| (v.end.clone(), r.clone()))
                            ),
                            less_counts_and_sums[..q]
                        );
                    }
                });
            }
        }
    }

    #[test]
    fn test_wavelet_matrix_in_ranges() {
        for n in 0..=65 {
            for distinct in [1, 17, 65] {
                let keys: Vec<i64> = (0..n).map(|i| (i * 31 % distinct) as i64 - 5).collect();
                let wm = WaveletMatrix::new(keys.clone());
                let fold = wm.build_fold::<AdditiveOperation<_>>(&keys);
                for ranges in [
                    vec![],
                    std::iter::once(n / 3..n).collect(),
                    vec![0..0, n..n],
                    vec![0..n / 2, n..n, n / 3..n, 0..n],
                ] {
                    let mut sorted: Vec<_> = ranges.iter().flat_map(|r| &keys[r.clone()]).collect();
                    sorted.sort_unstable();
                    for range in [-9..60, -5..0, 0..17, 17..17, 9..60] {
                        assert_eq!(
                            wm.rank_range_in_ranges(range.clone(), &ranges),
                            sorted.iter().filter(|v| range.contains(v)).count()
                        );
                    }
                    assert_eq!(fold.fold_smallest_in_ranges(&ranges, 0), 0);
                    let mut sum = 0;
                    for (k, &&v) in sorted.iter().enumerate() {
                        sum += v;
                        assert_eq!(wm.quantile_in_ranges(&ranges, k), v);
                        assert_eq!(fold.fold_smallest_in_ranges(&ranges, k + 1), sum);
                    }
                }
            }
        }
    }

    #[test]
    fn quantile_xor() {
        let mut rng = Xorshift::default();
        let mut inputs = Xorshift::default();
        for keys in sequence_cases(&mut inputs, i64::MIN..=i64::MAX, 1..=128) {
            let n = keys.len();
            let wm = WaveletMatrix::new(keys.clone());
            for i in 0..1024 {
                let l = rng.random(0..n);
                let range = if i < 4 {
                    0..n
                } else {
                    l..rng.random(l + 1..=n)
                };
                let mask = match i {
                    0 => 0,
                    1 => i64::MIN,
                    2 => -1,
                    _ => rng.rand64() as i64,
                };
                let mut expected: Vec<_> = keys[range.clone()].iter().map(|x| x ^ mask).collect();
                expected.sort_unstable();
                for (k, x) in expected.into_iter().enumerate() {
                    assert_eq!(wm.quantile_xor(range.clone(), k, mask), x);
                }
            }
        }
    }

    #[test]
    fn sorted_prefixes() {
        let mut rng = Xorshift::default();
        for n in 0..=80 {
            let keys: Vec<i64> = (0..n).map(|_| rng.random(0..=n % 13) as i64).collect();
            let wm = WaveletMatrix::new(keys.clone());
            let fold = wm.build_fold::<AdditiveOperation<i64>>(&keys);
            for l in 0..=n {
                for r in l..=n {
                    let mut sorted = keys[l..r].to_vec();
                    sorted.sort_unstable();
                    let total: i64 = sorted.iter().sum();
                    let mut low = 0;
                    let mut high = 0;
                    for k in 0..=sorted.len() {
                        assert_eq!(fold.fold_largest(l..r, k), high);
                        if k == sorted.len() || sorted[k] > 0 {
                            assert_eq!(
                                fold.partition_point_smallest_acc(l..r, |&s| s <= low || s > total),
                                k
                            );
                        }
                        if k == sorted.len() || sorted[sorted.len() - k - 1] > 0 {
                            assert_eq!(fold.partition_point_largest_acc(l..r, |&s| s <= high), k);
                        }
                        if k < sorted.len() {
                            low += sorted[k];
                            high += sorted[sorted.len() - k - 1];
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn point_set_rectangles() {
        let mut rng = Xorshift::default();
        for n in 0..=224 {
            let keys: Vec<_> = (0..n).map(|_| rng.random(0usize..17)).collect();
            let wm = WaveletMatrix::new(keys.clone());
            let mut weights: Vec<_> = (0..n).collect();
            let mut seg = wm.build_point_set::<AdditiveOperation<usize>>(&weights);
            for i in 0..4096 {
                if n > 0 && i % 3 == 2 {
                    let p = rng.random(0..n);
                    let value = rng.random(0..=n);
                    if i % 2 == 0 {
                        weights[p] = value;
                        seg.set(p, value);
                    } else {
                        weights[p] += value;
                        seg.update(p, value);
                    }
                    assert_eq!(seg.get(p), weights[p]);
                }
                let l = rng.random(0..=n);
                let range = if i % 8 == 0 {
                    0..n
                } else {
                    l..rng.random(l..=n)
                };
                let x = if i % 2 == 0 { 0 } else { rng.random(0..=17) };
                let y = if i % 8 == 0 { 17 } else { rng.random(x..=17) };
                let expected = range
                    .clone()
                    .filter(|&p| (x..y).contains(&keys[p]))
                    .map(|p| weights[p])
                    .sum();
                assert_eq!(seg.fold_range(x..y, range.clone()), expected);
                if x == 0 {
                    assert_eq!(seg.fold_lessthan(y, range), expected);
                }
            }
        }
    }

    #[test]
    fn multiplicities() {
        let max = isize::MAX as usize;
        let wm = WaveletMatrix::new(vec![-1, 1]);
        for a in [1, max - 1, max, 0] {
            let b = max - a;
            let weighted = wm.build_weighted::<AdditiveOperation<i128>>(&[a, b]);
            assert_eq!(weighted.get(0), a);
            assert_eq!(weighted.get(1), b);
            assert_eq!(weighted.fold_with_count(0..2), (max, b as i128 - a as i128));
            if a > 0 {
                assert_eq!(weighted.quantile(0..2, a - 1), -1);
            }
            if b > 0 {
                assert_eq!(weighted.quantile(0..2, a), 1);
            }
            assert_eq!(weighted.fold_smallest(0..2, a), -(a as i128));
            assert_eq!(weighted.fold_largest(0..2, b), b as i128);
        }
        let mut rng = Xorshift::default();
        for n in 0..=80 {
            let keys: Vec<i32> = (0..n).map(|_| rng.random(-8..=8)).collect();
            let mut weights: Vec<usize> = (0..n).map(|_| rng.random(0..=4)).collect();
            let wm = WaveletMatrix::new(keys.clone());
            let mut weighted = wm.build_weighted::<AdditiveOperation<i64>>(&weights);
            for i in 0..1536 {
                if n != 0 && i > 0 {
                    let pos = rng.random(0..n);
                    let w = rng.random(0usize..=5);
                    if i % 2 == 0 {
                        weighted.set(pos, w);
                    } else {
                        weighted.update(pos, w as isize - weights[pos] as isize);
                    }
                    weights[pos] = w;
                    assert_eq!(weighted.get(pos), w);
                }
                let l = rng.random(0..=n);
                let range = if i % 8 == 0 {
                    0..n
                } else {
                    l..rng.random(l..=n)
                };
                let mut sorted: Vec<_> = range
                    .clone()
                    .flat_map(|p| std::iter::repeat_n(keys[p], weights[p]))
                    .collect();
                sorted.sort_unstable();
                let x = rng.random(-9..=9);
                let y = rng.random(-9..=9);
                let expected =
                    |values: &[i32]| (values.len(), values.iter().map(|&v| i64::from(v)).sum());
                let left = sorted.partition_point(|&v| v < x);
                let right = sorted.partition_point(|&v| v < y);
                assert_eq!(weighted.fold_with_count(range.clone()), expected(&sorted));
                assert_eq!(
                    weighted.fold_lessthan_with_count(x, range.clone()),
                    expected(&sorted[..left])
                );
                assert_eq!(
                    weighted.fold_range_with_count(x..y, range.clone()),
                    expected(&sorted[left..right.max(left)])
                );
                assert_eq!(
                    weighted.prev(x, range.clone()),
                    sorted.iter().copied().rfind(|&v| v < x)
                );
                assert_eq!(
                    weighted.next(x, range.clone()),
                    sorted.iter().copied().find(|&v| v >= x)
                );
                let k = match i % 4 {
                    0 => 0,
                    1 => sorted.len(),
                    _ => rng.random(0..=sorted.len()),
                };
                if k < sorted.len() {
                    assert_eq!(weighted.quantile(range.clone(), k), sorted[k]);
                    assert_eq!(
                        weighted.quantile_largest(range.clone(), k),
                        sorted[sorted.len() - 1 - k]
                    );
                }
                assert_eq!(
                    weighted.fold_smallest(range.clone(), k),
                    sorted[..k].iter().map(|&x| i64::from(x)).sum()
                );
                assert_eq!(
                    weighted.fold_largest(range, k),
                    sorted[sorted.len() - k..]
                        .iter()
                        .map(|&x| i64::from(x))
                        .sum()
                );
            }
        }
    }

    fn for_each_backend<T>(wm: &mut WaveletMatrix<T>, mut test: impl FnMut(&WaveletMatrix<T>)) {
        test(wm);
        #[cfg(target_arch = "x86_64")]
        if wm.has_avx512_vpopcntdq {
            wm.has_avx512_vpopcntdq = false;
            test(wm);
            wm.has_avx512_vpopcntdq = true;
        }
    }
}
