use super::{RangeBoundsExt, prefetch_block};
use std::ops::{Range, RangeBounds};

/// Range addition and minimum (`MAX = false`) or maximum (`MAX = true`) for i32 and i64.
/// For other types or partition searches with indices, use
/// `LazySegmentTree<RangeArgExtremumRangeAdd<M>>`. For other actions use
/// `LazySegmentTree`, or `RangeLinearAddRangeMin` for index-linear increments.
/// Construction takes O(n) time and space, operations O(log n), and `fold_all` O(1).
#[derive(Clone, Debug)]
pub struct RangeAddRangeExtremum<T, const MAX: bool = false> {
    levels: Vec<Vec<Block<T>>>,
    total: T,
    len: usize,
}

impl<T, const MAX: bool> RangeAddRangeExtremum<T, MAX> {
    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Hints the cache for a future access; index need not be in bounds.
    pub fn prefetch(&self, mut index: usize) {
        for level in self.levels.iter().take(2) {
            index /= B;
            if let Some(block) = level.get(index) {
                prefetch_block(block);
            }
        }
    }
}

macro_rules! impl_extremum {
    ($t:ty, $simd:ident $(, $wide:ident)?) => {
        impl<const MAX: bool> RangeAddRangeExtremum<$t, MAX> {
            pub fn from_keys(keys: impl ExactSizeIterator<Item = $t>) -> Self {
                let len = keys.len();
                let mut layer = vec![Block([<$t>::MAX; B]); len.div_ceil(B)];
                for (i, x) in keys.enumerate() {
                    layer[i / B].0[i % B] = Self::encode(x);
                }
                let mut levels = Vec::new();
                let mut total = <$t>::MAX;
                while !layer.is_empty() {
                    let count = if layer.len() == 1 {
                        0
                    } else {
                        layer.len().div_ceil(B)
                    };
                    let mut upper = vec![Block([<$t>::MAX; B]); count];
                    for (i, block) in layer.iter_mut().enumerate() {
                        total = *block.0.iter().min().unwrap();
                        // The unsigned gap can span all bits. Bias it into signed order.
                        for x in &mut block.0 {
                            *x = x.wrapping_sub(total) ^ <$t>::MIN;
                        }
                        if let Some(parent) = upper.get_mut(i / B) {
                            parent.0[i % B] = total;
                        }
                    }
                    levels.push(layer);
                    layer = upper;
                }
                Self { levels, total, len }
            }

            /// Adds `value` to each key. Every resulting key must fit in the element type.
            pub fn update<R>(&mut self, range: R, value: $t)
            where
                R: RangeBounds<usize>,
            {
                let range = range.to_range_bounded(0, self.len).expect("invalid range");
                if range.is_empty() {
                    return;
                }
                let mut l = range.start;
                let mut r = range.end - 1;
                let (delta, lower) = if MAX {
                    (value.wrapping_neg(), value.max(0).wrapping_neg())
                } else {
                    (value, value.min(0))
                };
                $(
                #[cfg(target_arch = "x86_64")]
                if use_avx512() {
                    // SAFETY: AVX-512F is available.
                    return unsafe {
                        $wide::update(&mut self.levels, &mut self.total, l, r, delta, lower)
                    };
                }
                )?
                #[cfg(target_arch = "x86_64")]
                if is_x86_feature_detected!("avx2") {
                    // SAFETY: AVX2 is available.
                    return unsafe {
                        $simd::update(&mut self.levels, &mut self.total, l, r, delta, lower)
                    };
                }
                let (mut left, mut right) = (delta, delta);
                for level in &mut self.levels {
                    let (a, b) = (l % B, r % B);
                    l /= B;
                    r /= B;
                    let edit = |block: &mut Block<$t>, start, end, first, last| {
                        let mut shift = 0;
                        for (i, x) in block.0.iter_mut().enumerate() {
                            let add = if i == start {
                                first
                            } else if i == end {
                                last
                            } else if start < i && i < end {
                                delta
                            } else {
                                0
                            };
                            let old = *x;
                            *x = old.wrapping_add(add);
                            // The minimum moves by d in [lower, lower + |value|].
                            // Gaps >= 2^(bits-1) cannot improve that upper bound.
                            if old < 0 {
                                shift = shift.min(x.wrapping_sub(lower));
                            }
                        }
                        let d = (shift ^ <$t>::MIN).wrapping_add(lower);
                        for x in &mut block.0 {
                            *x = x.wrapping_sub(d);
                        }
                        d
                    };
                    if l == r {
                        left = edit(&mut level[l], a, b, left, right);
                    } else {
                        left = edit(&mut level[l], a, B, left, 0);
                        right = edit(
                            &mut level[r],
                            0,
                            b,
                            if b == 0 { right } else { delta },
                            right,
                        );
                    }
                }
                self.total = self.total.wrapping_add(left);
            }

            /// Returns the extremum or, for an empty range, the identity of min or max.
            pub fn fold<R>(&self, range: R) -> $t
            where
                R: RangeBounds<usize>,
            {
                let range = range.to_range_bounded(0, self.len).expect("invalid range");
                if range.is_empty() {
                    return Self::encode(<$t>::MAX);
                }
                $(
                #[cfg(target_arch = "x86_64")]
                if use_avx512() {
                    // SAFETY: AVX-512F is available.
                    return Self::encode(unsafe {
                        $wide::fold(&self.levels, self.total, range.start, range.end - 1)
                    });
                }
                )?
                #[cfg(target_arch = "x86_64")]
                if is_x86_feature_detected!("avx2") {
                    // SAFETY: AVX2 is available.
                    return Self::encode(unsafe {
                        $simd::fold(&self.levels, self.total, range.start, range.end - 1)
                    });
                }
                let mut best = <$t>::MAX;
                let (mut left, mut right) = (self.total, self.total);
                for (h, level) in self.levels.iter().enumerate().rev() {
                    let l = range.start >> (3 * h);
                    let r = (range.end - 1) >> (3 * h);
                    let (a, b) = (l % B, r % B);
                    let x = &level[l / B].0;
                    let y = &level[r / B].0;
                    left ^= <$t>::MIN;
                    right ^= <$t>::MIN;
                    for i in 0..B {
                        if a < i && (l / B != r / B || i < b) {
                            best = best.min(left.wrapping_add(x[i]));
                        }
                        if l / B != r / B && i < b {
                            best = best.min(right.wrapping_add(y[i]));
                        }
                    }
                    left = left.wrapping_add(x[a]);
                    right = right.wrapping_add(y[b]);
                }
                Self::encode(best.min(left).min(right))
            }

            pub fn fold_all(&self) -> $t {
                Self::encode(self.total)
            }

            /// Returns the leftmost position attaining the extremum, or None for an empty range.
            pub fn extremum_index<R>(&self, range: R) -> Option<usize>
            where
                R: RangeBounds<usize>,
            {
                let range = range.to_range_bounded(0, self.len).expect("invalid range");
                if range.is_empty() {
                    return None;
                }
                let target = Self::encode(self.fold(range.clone()));
                self.find(self.levels.len() - 1, 0, self.total, &range, target)
            }

            pub fn get(&self, mut index: usize) -> $t {
                assert!(index < self.len);
                let mut x = self.total;
                for level in &self.levels {
                    x = x.wrapping_add(level[index / B].0[index % B] ^ <$t>::MIN);
                    index /= B;
                }
                Self::encode(x)
            }

            pub fn set(&mut self, index: usize, value: $t) {
                let mut x = self.get(index);
                // An arbitrary replacement can require up to three representable additions.
                while x != value {
                    let d = value.saturating_sub(x);
                    self.update(index..=index, d);
                    x += d;
                }
            }

            fn encode(value: $t) -> $t {
                if MAX { !value } else { value }
            }

            fn find(
                &self,
                h: usize,
                block: usize,
                parent: $t,
                range: &Range<usize>,
                target: $t,
            ) -> Option<usize> {
                let begin = (range.start >> (3 * h)).max(block * B);
                let end = ((range.end - 1) >> (3 * h)).min(block * B + B - 1);
                for i in begin..=end {
                    let x = (parent ^ <$t>::MIN).wrapping_add(self.levels[h][block].0[i % B]);
                    if x > target {
                        continue;
                    }
                    if h == 0 {
                        return Some(i);
                    }
                    if let Some(index) = self.find(h - 1, i, x, range, target) {
                        return Some(index);
                    }
                }
                None
            }
        }
    };
}

impl_extremum!(i32, simd32);
impl_extremum!(i64, simd64, simd512);

const B: usize = 8;

#[derive(Clone, Debug)]
#[repr(C, align(32))]
struct Block<T>([T; B]);

// Avoid per-operation detection on short ranges when the build already targets AVX2.
#[cfg(target_arch = "x86_64")]
#[inline]
fn use_avx512() -> bool {
    (cfg!(target_feature = "avx512f") || !cfg!(target_feature = "avx2"))
        && is_x86_feature_detected!("avx512f")
}

#[cfg(target_arch = "x86_64")]
macro_rules! vector {
    ($module:ident, $t:ty, $feature:literal, $v:ty, $n:expr, $set:ident, $add:ident,
        $sub:ident, $and:ident, $andnot:ident, $or:ident, $xor:ident,
        $load:ident, $store:ident, $min:ident $($extra:item)*) => {
        mod $module {
            use super::{B, Block};
            use std::arch::x86_64::*;

            #[target_feature(enable = $feature)]
            pub fn update(levels: &mut [Vec<Block<$t>>], total: &mut $t, mut l: usize, mut r: usize, delta: $t, lower: $t) {
                let x = $set(delta);
                let low = $set(lower);
                let (mut left, mut right) = (x, x);
                for level in levels {
                    let (a, b) = (l % B, r % B);
                    let same = l == r;
                    l /= B;
                    r /= B;
                    if l == r {
                        if same {
                            right = $set(0);
                        }
                        left = change(&mut level[l], a, b, x, left, right, low);
                    } else {
                        left = change(&mut level[l], a, B, x, left, $set(0), low);
                        right = change(&mut level[r], B, b, x, $set(0), right, low);
                    }
                }
                *total = total.wrapping_add(first(left));
            }

            #[target_feature(enable = $feature)]
            pub fn fold(levels: &[Vec<Block<$t>>], total: $t, left: usize, right: usize) -> $t {
                let (mut x, mut y) = (total, total);
                let mut best = [$set(<$t>::MAX); $n];
                for (h, level) in levels.iter().enumerate().rev() {
                    let l = left >> (3 * h);
                    let r = right >> (3 * h);
                    let (a, b) = (l % B, r % B);
                    let u = &level[l / B];
                    let v = &level[r / B];
                    x ^= <$t>::MIN;
                    y ^= <$t>::MIN;
                    for (i, m) in best.iter_mut().enumerate() {
                        let after = load(&MASKS[a + 1], i);
                        let from = load(&MASKS[b], i);
                        let z = $add(load(u, i), $set(x));
                        if l / B == r / B {
                            *m = select($andnot(from, after), *m, $min(*m, z));
                        } else {
                            *m = select(after, *m, $min(*m, z));
                            let z = $add(load(v, i), $set(y));
                            *m = select(from, $min(*m, z), *m);
                        }
                    }
                    x = x.wrapping_add(u.0[a]);
                    y = y.wrapping_add(v.0[b]);
                }
                x.min(y).min(first(reduce(best)))
            }

            $($extra)*

            const MASKS: [Block<$t>; B + 1] = {
                let mut masks = [const { Block([0; B]) }; B + 1];
                let mut i = 0;
                while i < B {
                    let mut j = i;
                    while j < B {
                        masks[i].0[j] = -1;
                        j += 1;
                    }
                    i += 1;
                }
                masks
            };

            #[inline]
            #[target_feature(enable = $feature)]
            fn load(block: &Block<$t>, i: usize) -> $v {
                // SAFETY: each chunk is a full vector. AVX2 chunks are 32-byte aligned.
                unsafe { $load(block.0.as_chunks::<{ B / $n }>().0[i].as_ptr().cast()) }
            }

            #[inline]
            #[target_feature(enable = $feature)]
            fn change(block: &mut Block<$t>, a: usize, b: usize, delta: $v, left: $v, right: $v, lower: $v) -> $v {
                let zero = $set(0);
                let mut next = [zero; $n];
                let mut candidates = [zero; $n];
                for i in 0..$n {
                    let after = if a == B { $set(-1) } else { load(&MASKS[a + 1], i) };
                    let from = load(&MASKS[b], i);
                    let mut add = $and(delta, $andnot(from, after));
                    if a != B {
                        add = $or(add, $andnot(after, $and(load(&MASKS[a], i), left)));
                    }
                    if b != B {
                        add = $or(add, $andnot(load(&MASKS[b + 1], i), $and(from, right)));
                    }
                    let old = load(block, i);
                    next[i] = $add(old, add);
                    candidates[i] = select(old, zero, $sub(next[i], lower));
                }
                let shift = $add(reduce(candidates), $xor(lower, $set(<$t>::MIN)));
                for (i, x) in next.into_iter().enumerate() {
                    // SAFETY: vectors partition the block. Only AVX2 requires 32-byte alignment.
                    unsafe { $store(block.0.as_mut_ptr().cast::<$v>().add(i), $sub(x, shift)) };
                }
                shift
            }
        }
    };
}

#[cfg(target_arch = "x86_64")]
macro_rules! avx2 {
    ($module:ident, $t:ty, $n:expr, $set:ident, $add:ident, $sub:ident, $extract:ident,
        $to:ident, $blend:ident, $from:ident, $min:ident $($extra:item)*) => {
        vector!($module, $t, "avx2", __m256i, $n, $set, $add, $sub,
            _mm256_and_si256, _mm256_andnot_si256, _mm256_or_si256, _mm256_xor_si256,
            _mm256_load_si256, _mm256_store_si256, $min
            #[inline]
            #[target_feature(enable = "avx2")]
            fn first(x: __m256i) -> $t {
                $extract::<0>(x)
            }
            #[inline]
            #[target_feature(enable = "avx2")]
            fn select(mask: __m256i, a: __m256i, b: __m256i) -> __m256i {
                $from($blend($to(a), $to(b), $to(mask)))
            }

            #[inline]
            #[target_feature(enable = "avx2")]
            fn reduce(parts: [__m256i; $n]) -> __m256i {
                let v = $min(parts[0], parts[$n - 1]);
                let v = $min(v, _mm256_permute2x128_si256::<1>(v, v));
                let v = $min(v, _mm256_shuffle_epi32::<78>(v));
                if <$t>::BITS == 32 {
                    $min(v, _mm256_shuffle_epi32::<177>(v))
                } else {
                    v
                }
            }

            $($extra)*
        );
    };
}

#[cfg(target_arch = "x86_64")]
avx2!(
    simd32,
    i32,
    1,
    _mm256_set1_epi32,
    _mm256_add_epi32,
    _mm256_sub_epi32,
    _mm256_extract_epi32,
    _mm256_castsi256_ps,
    _mm256_blendv_ps,
    _mm256_castps_si256,
    _mm256_min_epi32
);
#[cfg(target_arch = "x86_64")]
avx2!(simd64, i64, 2, _mm256_set1_epi64x, _mm256_add_epi64, _mm256_sub_epi64,
    _mm256_extract_epi64, _mm256_castsi256_pd, _mm256_blendv_pd, _mm256_castpd_si256, min64
    #[inline]
    #[target_feature(enable = "avx2")]
    fn min64(a: __m256i, b: __m256i) -> __m256i {
        select(_mm256_cmpgt_epi64(a, b), a, b)
    }
);

#[cfg(target_arch = "x86_64")]
vector!(simd512, i64, "avx512f", __m512i, 1, _mm512_set1_epi64,
    _mm512_add_epi64, _mm512_sub_epi64, _mm512_and_si512, _mm512_andnot_si512,
    _mm512_or_si512, _mm512_xor_si512, _mm512_loadu_si512, _mm512_storeu_si512, _mm512_min_epi64
    #[inline]
    #[target_feature(enable = "avx512f")]
    fn first(x: __m512i) -> i64 {
        _mm_cvtsi128_si64(_mm512_castsi512_si128(x))
    }

    #[inline]
    #[target_feature(enable = "avx512f")]
    fn select(mask: __m512i, a: __m512i, b: __m512i) -> __m512i {
        _mm512_mask_blend_epi64(_mm512_cmpgt_epi64_mask(_mm512_setzero_si512(), mask), a, b)
    }

    #[inline]
    #[target_feature(enable = "avx512f")]
    fn reduce([v]: [__m512i; 1]) -> __m512i {
        let v = _mm512_min_epi64(v, _mm512_shuffle_i64x2::<78>(v, v));
        let v = _mm512_min_epi64(v, _mm512_shuffle_i64x2::<177>(v, v));
        _mm512_min_epi64(v, _mm512_shuffle_epi32::<78>(v))
    }
);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::{WithEmptySegment, Xorshift};

    #[test]
    fn test_range_add_range_extremum() {
        let mut rng = Xorshift::default();
        macro_rules! check {
            ($t:ty) => {
                for n in [
                    0usize, 1, 7, 8, 9, 63, 64, 65, 511, 512, 513, 4095, 4096, 4097,
                ] {
                    let mut a: Vec<_> = if n == 64 {
                        vec![0; n]
                    } else {
                        (0..n).map(|_| rng.random(-4..=4)).collect()
                    };
                    if n == 8 {
                        a[..2].copy_from_slice(&[<$t>::MIN, <$t>::MAX]);
                    }
                    let mut min = RangeAddRangeExtremum::<$t>::from_keys(a.iter().copied());
                    let mut max = RangeAddRangeExtremum::<$t, true>::from_keys(a.iter().copied());
                    assert_eq!(min.len(), n);
                    assert_eq!(max.is_empty(), n == 0);
                    min.prefetch(usize::MAX);
                    for turn in 0..1024 {
                        let (l, r) = rng.random(WithEmptySegment(n));
                        let range = match turn % 16 {
                            0 => 0..n,
                            1 => n..n,
                            2 => 0..n.min(8),
                            3 => n.saturating_sub(65)..n,
                            _ => l..r,
                        };
                        if n > 0 && turn % 5 == 1 {
                            let i = rng.random(0..n);
                            let x = match turn % 4 {
                                0 => <$t>::MIN,
                                1 => <$t>::MAX,
                                2 => 0,
                                _ => rng.rand64() as $t,
                            };
                            min.set(i, x);
                            max.set(i, x);
                            a[i] = x;
                        } else {
                            let mut d = match turn % 8 {
                                0 => <$t>::MIN,
                                1 => <$t>::MAX,
                                2 => rng.rand64() as $t,
                                _ => rng.random(-3..=3),
                            };
                            for &x in &a[range.clone()] {
                                d = d.clamp(
                                    <$t>::MIN.saturating_sub(x),
                                    <$t>::MAX.saturating_sub(x),
                                );
                            }
                            min.update(range.clone(), d);
                            max.update(range.clone(), d);
                            for x in &mut a[range.clone()] {
                                *x += d;
                            }
                        }
                        if n > 0 {
                            let i = rng.random(0..n);
                            assert_eq!(min.get(i), a[i]);
                            assert_eq!(max.get(i), a[i]);
                        }
                        let range = if turn % 3 == 2 { 0..l } else { range };
                        let lo = range.clone().min_by_key(|&i| a[i]);
                        let hi = range.clone().min_by_key(|&i| !a[i]);
                        assert_eq!(min.extremum_index(range.clone()), lo);
                        assert_eq!(max.extremum_index(range.clone()), hi);
                        assert_eq!(min.fold(range.clone()), lo.map_or(<$t>::MAX, |i| a[i]));
                        assert_eq!(max.fold(range), hi.map_or(<$t>::MIN, |i| a[i]));
                        assert_eq!(min.fold_all(), *a.iter().min().unwrap_or(&<$t>::MAX));
                        assert_eq!(max.fold_all(), *a.iter().max().unwrap_or(&<$t>::MIN));
                    }
                }
            };
        }
        check!(i32);
        check!(i64);
    }
}
