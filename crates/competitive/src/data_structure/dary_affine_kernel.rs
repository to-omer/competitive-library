use super::{
    DaryDualKernel, DaryLazyKernel, DarySegmentGroup, DarySegmentKernel, MIntBase, MIntConvert,
    mint_basic, montgomery,
};
#[cfg(target_arch = "x86_64")]
use super::{SimdBackend, montgomery_simd, simd_backend};

#[codesnip::entry("_DaryAffineArithmetic", include("MInt", "montgomery"))]
pub mod dary_affine_arithmetic {
    pub use super::{
        mint_basic::MInt998244353 as M,
        montgomery::{Modulo998244353 as Mod, MontgomeryReduction32},
    };
    pub use std::ops::Range;

    pub const B: usize = 16;
    pub const ONE: u32 = Mod::N1;
    pub const REV: [usize; 16] = [0, 8, 4, 12, 2, 10, 6, 14, 1, 9, 5, 13, 3, 11, 7, 15];
    #[cfg(target_arch = "x86_64")]
    pub const PREFIX_MASK: [u16; 17] = {
        let mut a = [0; 17];
        let mut i = 0;
        while i < 16 {
            a[i + 1] = a[i] | (1 << REV[i]);
            i += 1;
        }
        a
    };
    pub type Affine = (u32, u32);

    // Residues are below 2p; an unreduced sum is at most 4p - 2 < 2^32.
    #[inline]
    pub fn mod_add(x: u32, y: u32) -> u32 {
        let z = x + y;
        if z >= 2 * Mod::MOD {
            z - 2 * Mod::MOD
        } else {
            z
        }
    }
    #[inline]
    pub fn mod_sub(x: u32, y: u32) -> u32 {
        if x < y { x + 2 * Mod::MOD - y } else { x - y }
    }
    #[inline]
    pub fn mod_mul(x: u32, y: u32) -> u32 {
        // With R = 2^32, the corrected product is at most (2p - 1)^2 + (R - 1)p < 2pR.
        let z = x as u64 * y as u64;
        ((z + (z as u32).wrapping_mul(Mod::R) as u64 * Mod::MOD as u64) >> 32) as u32
    }

    #[inline]
    pub fn mul_sum(a: u32, b: u32, c: u32, d: u32) -> u32 {
        // The corrected sum is at most 2(2p - 1)^2 + (R - 1)p < 3pR.
        let product = a as u64 * b as u64 + c as u64 * d as u64;
        let reduced = ((product + (product as u32).wrapping_mul(Mod::R) as u64 * Mod::MOD as u64)
            >> 32) as u32;
        reduced.min(reduced.wrapping_sub(2 * Mod::MOD))
    }

    #[inline]
    pub fn compose(left: Affine, right: Affine) -> Affine {
        (
            mod_mul(left.0, right.0),
            mod_add(mod_mul(left.1, right.0), right.1),
        )
    }
}

#[codesnip::entry("_DarySumLeaf", include("_DaryAffineArithmetic"))]
pub mod dary_sum_leaf {
    use super::dary_affine_arithmetic::*;
    #[cfg(target_arch = "x86_64")]
    use super::dary_sum_vector;

    #[repr(C, align(64))]
    #[derive(Clone, Debug)]
    pub struct SumLeaf<const W: usize> {
        pub values: [u32; B],
        pub weights: [u32; W],
    }

    #[repr(C, align(64))]
    #[derive(Clone, Debug)]
    pub struct AffineTagBlock {
        pub mul: [u32; B],
        pub add: [u32; B],
    }

    impl AffineTagBlock {
        pub fn new() -> Self {
            Self {
                mul: [1; B],
                add: [0; B],
            }
        }
        #[inline]
        pub fn get(&self, i: usize) -> Affine {
            (self.mul[i], self.add[i])
        }
        #[inline]
        pub fn clear(&mut self, i: usize) {
            self.mul[i] = 1;
            self.add[i] = 0;
        }
    }

    impl<const W: usize> SumLeaf<W> {
        pub fn new(keys: impl Iterator<Item = (u32, u32)>) -> Self {
            let mut node = Self {
                values: [0; B],
                weights: [0; W],
            };
            for (i, (x, w)) in keys.enumerate() {
                node.values[i] = x;
                if W != 0 {
                    node.weights[i] = w;
                }
            }
            node
        }

        // The caller must support ISA and supply a range within the block.
        pub unsafe fn fold<const ISA: u8>(&self, range: Range<usize>) -> (u32, u32) {
            let sum = |v: &[u32; B]| {
                #[cfg(target_arch = "x86_64")]
                if ISA != 0 {
                    // SAFETY: the caller guarantees ISA and valid lanes.
                    return unsafe {
                        if ISA == 1 {
                            dary_sum_vector::avx2::sum(v, range.clone())
                        } else {
                            dary_sum_vector::avx512::sum(v, range.clone())
                        }
                    };
                }
                (v[range.clone()].iter().map(|&x| u64::from(x)).sum::<u64>() % u64::from(Mod::MOD))
                    as u32
            };
            (
                sum(&self.values),
                if W == 0 {
                    0
                } else {
                    sum(self.weights.first_chunk().unwrap())
                },
            )
        }
    }

    #[inline]
    pub fn mul(a: u32, b: u32) -> u32 {
        (a as u64 * b as u64 % Mod::MOD as u64) as u32
    }
    #[inline]
    pub fn apply(value: u32, tag: Affine) -> u32 {
        ((value as u64 * tag.0 as u64 + tag.1 as u64) % Mod::MOD as u64) as u32
    }
    #[inline]
    pub fn scaled(x: u32) -> u32 {
        (((x as u64) << 32) / Mod::MOD as u64) as u32
    }
    #[inline]
    pub fn then(old: Affine, later: Affine) -> Affine {
        (mul(old.0, later.0), apply(old.1, later))
    }

    // The caller must support ISA and supply a range within the block.
    // Unweighted lanes are treated as having width elements, including any padding.
    #[inline(always)]
    pub unsafe fn edit<const ISA: u8, const W: usize>(
        values: Option<&mut SumLeaf<W>>,
        tags: Option<&mut AffineTagBlock>,
        width: usize,
        range: Range<usize>,
        action: Affine,
        carry: Affine,
    ) -> u32 {
        let width = (width % Mod::MOD as usize) as u32;
        #[cfg(target_arch = "x86_64")]
        if ISA != 0 {
            // SAFETY: the caller guarantees the features for ISA.
            return unsafe {
                if ISA == 1 {
                    dary_sum_vector::avx2::edit(values, tags, width, range, action, carry)
                } else {
                    dary_sum_vector::avx512::edit(values, tags, width, range, action, carry)
                }
            };
        }
        // Selecting from two suffix masks keeps the portable loop vectorizable.
        const MASKS: [[u32; B]; B + 1] = {
            let mut masks = [[0; B]; B + 1];
            let mut i = 0;
            while i < B {
                let mut j = i;
                while j < B {
                    masks[i][j] = u32::MAX;
                    j += 1;
                }
                i += 1;
            }
            masks
        };
        let start = &MASKS[range.start];
        let end = &MASKS[range.end];
        let combined = then(carry, action);
        let left = scaled(carry.0);
        let right = scaled(combined.0);
        let transform = |values: &mut [u32; B], outside: u32, inside: u32| {
            for (i, x) in values.iter_mut().enumerate() {
                let mask = start[i] ^ end[i];
                let select = |a: u32, b: u32| (a & !mask) | (b & mask);
                let a = select(carry.0, combined.0);
                let b = select(outside, inside);
                let q = ((u64::from(*x) * u64::from(select(left, right))) >> 32) as u32;
                let y = x.wrapping_mul(a).wrapping_sub(q.wrapping_mul(Mod::MOD)) + b;
                *x = y.min(y.wrapping_sub(2 * Mod::MOD));
            }
        };
        if let Some(tags) = tags {
            transform(&mut tags.mul, 0, 0);
            transform(&mut tags.add, carry.1, combined.1);
        }
        let Some(v) = values else { return 0 };
        if W == 0 {
            transform(&mut v.values, mul(width, carry.1), mul(width, combined.1));
        } else {
            for (i, x) in v.values.iter_mut().enumerate() {
                let (a, b) = if range.contains(&i) { combined } else { carry };
                let mapped = *x as u64 * a as u64 + v.weights[i] as u64 * b as u64;
                *x = (mapped % Mod::MOD as u64) as u32;
            }
        }
        (v.values.iter().map(|&x| u64::from(x)).sum::<u64>() % u64::from(Mod::MOD)) as u32
    }
}

#[codesnip::entry("_DarySumLeaf")]
#[cfg(target_arch = "x86_64")]
pub mod dary_sum_vector {
    use super::{dary_affine_arithmetic::*, dary_sum_leaf::*};
    use std::arch::x86_64::*;

    macro_rules! define_vector {
        ($feature:literal,$lanes:expr,$v:ty,$set:ident,$load:ident,$store:ident,$add:ident,$sub:ident,$min:ident,$mul:ident,$lo:ident,$shr:ident) => {
            #[target_feature(enable=$feature)]
            pub fn sum(values: &[u32; B], range: Range<usize>) -> u32 {
                let mut total = $set(0);
                for i in (0..B).step_by($lanes) {
                    // SAFETY: each iteration loads one full vector.
                    let x = unsafe { $load(values.as_ptr().add(i).cast()) };
                    // At most two vectors contribute, so each lane is below 4p < 2^32.
                    total = $add(total, blend(mask(range.start, range.end, i), $set(0), x));
                }
                reduce(total)
            }

            #[inline]
            #[target_feature(enable=$feature)]
            pub fn edit<const W: usize>(
                mut values: Option<&mut SumLeaf<W>>,
                mut tags: Option<&mut AffineTagBlock>,
                width: u32,
                range: Range<usize>,
                action: Affine,
                carry: Affine,
            ) -> u32 {
                const {
                    assert!(W == 0 || W == B);
                }
                let combined = then(carry, action);
                let mut total = $set(0);
                for i in (0..B).step_by($lanes) {
                    let m = mask(range.start, range.end, i);
                    let select = |x: u32, y: u32| blend(m, $set(x as i32), $set(y as i32));
                    let a = select(carry.0, combined.0);
                    let q = select(scaled(carry.0), scaled(combined.0));
                    let b = select(carry.1, combined.1);
                    if let Some(t) = &mut tags {
                        // SAFETY: each array contains a full vector at i.
                        unsafe {
                            let p = t.mul.as_mut_ptr().add(i).cast();
                            $store(p, multiply($load(p), a, q));
                            let p = t.add.as_mut_ptr().add(i).cast();
                            $store(p, add(multiply($load(p), a, q), b));
                        }
                    }
                    if let Some(v) = &mut values {
                        let offset = if W != 0 {
                            // SAFETY: nonempty weights contain B lanes.
                            let w = unsafe { $load(v.weights.as_ptr().add(i).cast()) };
                            multiply(w, b, select(scaled(carry.1), scaled(combined.1)))
                        } else if tags.is_none() {
                            b
                        } else {
                            select(mul(carry.1, width), mul(combined.1, width))
                        };
                        // SAFETY: the vector at i lies within the B values.
                        let x = unsafe {
                            let p = v.values.as_mut_ptr().add(i).cast();
                            let x = add(multiply($load(p), a, q), offset);
                            $store(p, x);
                            x
                        };
                        total = $add(total, x);
                    }
                }
                reduce(total)
            }

            #[inline]
            #[target_feature(enable=$feature)]
            fn add(x: $v, y: $v) -> $v {
                let z = $add(x, y);
                $min(z, $sub(z, $set((2 * Mod::MOD) as i32)))
            }
            #[inline]
            #[target_feature(enable=$feature)]
            fn multiply(x: $v, y: $v, scaled: $v) -> $v {
                // With x < 2p, y < p, q = high(x * floor(2^32 y / p))
                // underestimates floor(xy/p) by at most one. Thus xy - qp fits in 32 bits.
                let even = $shr::<32>($mul(x, scaled));
                let odd = $mul($shr::<32>(x), $shr::<32>(scaled));
                $sub($lo(x, y), $lo(interleave(even, odd), $set(Mod::MOD as i32)))
            }
        };
    }
    pub mod avx2 {
        use super::*;
        define_vector!(
            "avx2",
            8,
            __m256i,
            _mm256_set1_epi32,
            _mm256_loadu_si256,
            _mm256_storeu_si256,
            _mm256_add_epi32,
            _mm256_sub_epi32,
            _mm256_min_epu32,
            _mm256_mul_epu32,
            _mm256_mullo_epi32,
            _mm256_srli_epi64
        );

        #[inline]
        #[target_feature(enable = "avx2")]
        fn reduce(value: __m256i) -> u32 {
            let even = _mm256_and_si256(value, _mm256_set1_epi64x(u32::MAX as i64));
            let pairs = _mm256_add_epi64(even, _mm256_srli_epi64::<32>(value));
            let halves = _mm_add_epi64(
                _mm256_castsi256_si128(pairs),
                _mm256_extracti128_si256::<1>(pairs),
            );
            let sum = (_mm_cvtsi128_si64(halves) as u64) + (_mm_extract_epi64::<1>(halves) as u64);
            (sum % Mod::MOD as u64) as u32
        }

        #[target_feature(enable = "avx2")]
        #[inline]
        fn mask(start: usize, end: usize, base: usize) -> __m256i {
            let lanes = _mm256_add_epi32(
                _mm256_setr_epi32(0, 1, 2, 3, 4, 5, 6, 7),
                _mm256_set1_epi32(base as i32),
            );
            _mm256_and_si256(
                _mm256_cmpgt_epi32(lanes, _mm256_set1_epi32(start as i32 - 1)),
                _mm256_cmpgt_epi32(_mm256_set1_epi32(end as i32), lanes),
            )
        }
        #[target_feature(enable = "avx2")]
        #[inline]
        fn blend(mask: __m256i, left: __m256i, right: __m256i) -> __m256i {
            _mm256_castps_si256(_mm256_blendv_ps(
                _mm256_castsi256_ps(left),
                _mm256_castsi256_ps(right),
                _mm256_castsi256_ps(mask),
            ))
        }
        #[target_feature(enable = "avx2")]
        #[inline]
        fn interleave(even: __m256i, odd: __m256i) -> __m256i {
            _mm256_blend_epi32::<170>(even, odd)
        }
    }
    pub mod avx512 {
        use super::*;
        define_vector!(
            "avx512f",
            16,
            __m512i,
            _mm512_set1_epi32,
            _mm512_loadu_si512,
            _mm512_storeu_si512,
            _mm512_add_epi32,
            _mm512_sub_epi32,
            _mm512_min_epu32,
            _mm512_mul_epu32,
            _mm512_mullo_epi32,
            _mm512_srli_epi64
        );

        #[inline]
        #[target_feature(enable = "avx512f")]
        fn reduce(value: __m512i) -> u32 {
            let even = _mm512_and_si512(value, _mm512_set1_epi64(u32::MAX as i64));
            let pairs = _mm512_add_epi64(even, _mm512_srli_epi64::<32>(value));
            ((_mm512_reduce_add_epi64(pairs) as u64) % Mod::MOD as u64) as u32
        }

        #[target_feature(enable = "avx512f")]
        #[inline]
        fn mask(start: usize, end: usize, _base: usize) -> __mmask16 {
            (((1u32 << end) - 1) ^ ((1u32 << start) - 1)) as u16
        }
        #[target_feature(enable = "avx512f")]
        #[inline]
        fn blend(mask: __mmask16, left: __m512i, right: __m512i) -> __m512i {
            _mm512_mask_blend_epi32(mask, left, right)
        }
        #[target_feature(enable = "avx512f")]
        #[inline]
        fn interleave(even: __m512i, odd: __m512i) -> __m512i {
            _mm512_mask_blend_epi32(0xaaaa, even, odd)
        }
    }
}

#[codesnip::entry("_DaryCompositeLeaf")]
#[repr(C, align(64))]
#[derive(Clone, Debug)]
pub struct CompositeLeaf {
    mul: [u32; dary_affine_arithmetic::B],
    add: [u32; dary_affine_arithmetic::B],
}

#[codesnip::entry(
    "_DaryCompositeLeaf",
    include("_DaryAffineArithmetic", "montgomery_simd")
)]
pub mod dary_composite_leaf {
    #[cfg(target_arch = "x86_64")]
    use super::bitrev_vector;
    use super::{CompositeLeaf, dary_affine_arithmetic::*};
    pub fn leaf(keys: impl Iterator<Item = Affine>) -> CompositeLeaf {
        let mut node = CompositeLeaf {
            mul: [ONE; B],
            add: [0; B],
        };
        for (lane, (mul, add)) in keys.enumerate() {
            node.mul[REV[lane]] = mul;
            node.add[REV[lane]] = add;
        }
        node
    }
    pub unsafe fn refold<const ISA: u8>(node: &CompositeLeaf) -> Affine {
        #[cfg(target_arch = "x86_64")]
        if ISA != 0 {
            // SAFETY: the caller guarantees ISA; the range is the whole block.
            return unsafe { bitrev_vector::fold::<ISA, true>(node, 0..B) };
        }
        let pair =
            |a: usize, b: usize| compose((node.mul[a], node.add[a]), (node.mul[b], node.add[b]));
        let quarter = |i: usize| {
            let [a, b, c, d] = REV.as_chunks::<4>().0[i];
            compose(pair(a, b), pair(c, d))
        };
        compose(
            compose(quarter(0), quarter(1)),
            compose(quarter(2), quarter(3)),
        )
    }

    pub unsafe fn fold<const ISA: u8>(node: &CompositeLeaf, range: Range<usize>) -> Affine {
        // Short fragments avoid the permutation cost of a vector reduction.
        #[cfg(target_arch = "x86_64")]
        if ISA != 0 && range.len() > 3 {
            // SAFETY: the caller guarantees ISA and bounded endpoints.
            return unsafe { bitrev_vector::fold::<ISA, false>(node, range) };
        }
        if range.is_empty() {
            return (ONE, 0);
        }
        let first = REV[range.start];
        (range.start + 1..range.end).fold((node.mul[first], node.add[first]), |value, lane| {
            compose(value, (node.mul[REV[lane]], node.add[REV[lane]]))
        })
    }
}

#[codesnip::entry("_DaryCompositeLeaf")]
#[cfg(target_arch = "x86_64")]
pub mod bitrev_vector {
    use super::montgomery_simd::*;
    use super::{CompositeLeaf, dary_affine_arithmetic::*};
    use std::arch::x86_64::*;
    pub unsafe fn fold<const ISA: u8, const FULL: bool>(
        node: &CompositeLeaf,
        range: Range<usize>,
    ) -> Affine {
        // SAFETY: the caller guarantees the features for ISA.
        unsafe {
            if ISA == 1 {
                avx2::<FULL>(node, range)
            } else {
                fold_avx512::<FULL>(node, range)
            }
        }
    }
    #[inline]
    #[target_feature(enable = "avx2")]
    fn even(x: __m256i, y: __m256i) -> __m256i {
        let t = _mm256_mul_epu32(x, y);
        let m = _mm256_mul_epu32(t, _mm256_set1_epi32(Mod::R as i32));
        _mm256_srli_epi64::<32>(_mm256_add_epi64(
            t,
            _mm256_mul_epu32(m, _mm256_set1_epi32(Mod::MOD as i32)),
        ))
    }
    #[inline]
    #[target_feature(enable = "avx2")]
    fn pairs(first: __m256i, second: __m256i) -> __m256i {
        let factor = _mm256_shuffle_epi32::<0xa0>(second);
        let shift = _mm256_blend_epi32::<0xaa>(_mm256_setzero_si256(), second);
        add_mod_256(
            montgomery_mul_256(
                first,
                factor,
                _mm256_set1_epi32(Mod::R as i32),
                _mm256_set1_epi32(Mod::MOD as i32),
            ),
            shift,
            _mm256_set1_epi32((2 * Mod::MOD) as i32),
        )
    }
    #[inline]
    #[target_feature(enable = "avx2")]
    fn avx2<const FULL: bool>(node: &CompositeLeaf, range: Range<usize>) -> Affine {
        let p = _mm256_set1_epi32(Mod::MOD as i32);
        let p2 = _mm256_add_epi32(p, p);
        let inv = _mm256_set1_epi32(Mod::R as i32);
        let one = _mm256_set1_epi32(ONE as i32);
        let zero = _mm256_setzero_si256();
        let mut a = [zero; 2];
        let mut b = [zero; 2];
        for base in [0, 8] {
            let lanes = _mm256_add_epi32(
                _mm256_setr_epi32(0, 8, 4, 12, 2, 10, 6, 14),
                _mm256_set1_epi32((base / 8) as i32),
            );
            let mask = if FULL {
                _mm256_set1_epi32(-1)
            } else {
                _mm256_and_si256(
                    _mm256_cmpgt_epi32(lanes, _mm256_set1_epi32(range.start as i32 - 1)),
                    _mm256_cmpgt_epi32(_mm256_set1_epi32(range.end as i32), lanes),
                )
            };
            // SAFETY: the arrays contain a full vector at either base.
            let (mul, add) = unsafe {
                (
                    _mm256_loadu_si256(node.mul.as_ptr().add(base).cast()),
                    _mm256_loadu_si256(node.add.as_ptr().add(base).cast()),
                )
            };
            a[base / 8] = _mm256_blendv_epi8(one, mul, mask);
            b[base / 8] = _mm256_blendv_epi8(zero, add, mask);
        }
        if !FULL && (range.end <= 8 || range.start >= 8) {
            if range.start >= 8 {
                for i in 0..2 {
                    a[i] = _mm256_srli_epi64::<32>(a[i]);
                    b[i] = _mm256_srli_epi64::<32>(b[i]);
                }
            }
            let mut x = even(a[0], a[1]);
            let mut y = add_mod_256(even(b[0], a[1]), b[1], p2);
            let rx = _mm256_permute2x128_si256::<1>(x, x);
            let ry = _mm256_permute2x128_si256::<1>(y, y);
            x = even(x, rx);
            y = add_mod_256(even(y, rx), ry, p2);
            let rx = _mm256_shuffle_epi32::<0xee>(x);
            let ry = _mm256_shuffle_epi32::<0xee>(y);
            x = even(x, rx);
            y = add_mod_256(even(y, rx), ry, p2);
            return (
                _mm256_extract_epi32::<0>(x) as u32,
                _mm256_extract_epi32::<0>(y) as u32,
            );
        }
        if !FULL {
            let x = montgomery_mul_256(a[0], a[1], inv, p);
            let y = add_mod_256(montgomery_mul_256(b[0], a[1], inv, p), b[1], p2);
            let low = _mm256_unpacklo_epi32(x, y);
            let high = _mm256_unpackhi_epi32(x, y);
            let first = _mm256_permute2x128_si256::<0x20>(low, high);
            let second = _mm256_permute2x128_si256::<0x31>(low, high);
            let quads = pairs(first, second);
            let halves = pairs(quads, _mm256_permute2x128_si256::<1>(quads, quads));
            let last = _mm256_castsi256_si128(halves);
            return compose(
                (
                    _mm_cvtsi128_si32(last) as u32,
                    _mm_extract_epi32::<1>(last) as u32,
                ),
                (
                    _mm_extract_epi32::<2>(last) as u32,
                    _mm_extract_epi32::<3>(last) as u32,
                ),
            );
        }
        reduce256(a, b)
    }
    macro_rules! packed_compose {
        ($mul:ident, $add:ident, $r:expr, $p:expr, $p2:expr; $a:expr, $b:expr, $ra:expr, $rb:expr) => {
            ($mul($a, $ra, $r, $p), $add($mul($b, $ra, $r, $p), $rb, $p2))
        };
    }

    macro_rules! reduce_packed {
        ($mul:ident, $add:ident, $r:ident, $p:ident, $p2:ident;
         ($a:ident, $b:ident); $($shuffle:expr),+) => {
            $(
                let next = $shuffle;
                ($a, $b) = packed_compose!(
                    $mul, $add, $r, $p, $p2; $a, $b, next($a), next($b)
                );
            )+
        };
    }

    #[inline]
    #[target_feature(enable = "avx2")]
    pub fn reduce256(a: [__m256i; 2], b: [__m256i; 2]) -> Affine {
        let p = _mm256_set1_epi32(Mod::MOD as i32);
        let p2 = _mm256_add_epi32(p, p);
        let inv = _mm256_set1_epi32(Mod::R as i32);
        let (mut a, mut b) = packed_compose!(
            montgomery_mul_256, add_mod_256, inv, p, p2; a[0], b[0], a[1], b[1]
        );
        reduce_packed!(montgomery_mul_256, add_mod_256, inv, p, p2; (a, b);
            |x| _mm256_permute2x128_si256::<1>(x, x),
            |x| _mm256_shuffle_epi32::<0xee>(x),
            |x| _mm256_shuffle_epi32::<0x55>(x)
        );
        (
            _mm256_extract_epi32::<0>(a) as u32,
            _mm256_extract_epi32::<0>(b) as u32,
        )
    }

    #[inline]
    #[target_feature(enable = "avx512f")]
    pub fn reduce512(mut a: __m512i, mut b: __m512i) -> Affine {
        let p = _mm512_set1_epi32(Mod::MOD as i32);
        let p2 = _mm512_add_epi32(p, p);
        let inv = _mm512_set1_epi32(Mod::R as i32);
        reduce_packed!(montgomery_mul_512, add_mod_512, inv, p, p2; (a, b);
            |x| _mm512_shuffle_i32x4::<0x4e>(x, x),
            |x| _mm512_shuffle_i32x4::<0xb1>(x, x),
            |x| _mm512_shuffle_epi32::<0x4e>(x),
            |x| _mm512_shuffle_epi32::<0xb1>(x)
        );
        (
            _mm_cvtsi128_si32(_mm512_castsi512_si128(a)) as u32,
            _mm_cvtsi128_si32(_mm512_castsi512_si128(b)) as u32,
        )
    }

    #[inline]
    #[target_feature(enable = "avx512f")]
    fn fold_avx512<const FULL: bool>(node: &CompositeLeaf, range: Range<usize>) -> Affine {
        avx2::<FULL>(node, range)
    }
}

#[codesnip::entry("DaryAffineSumKernel")]
pub use self::dary_affine_sum_kernel::DaryAffineSumKernel;
#[codesnip::entry("DaryAffineSumKernel", include("DaryLazySegmentTree", "_DarySumLeaf"))]
mod dary_affine_sum_kernel {
    use super::{DaryLazyKernel, dary_affine_arithmetic::*, dary_sum_leaf::*};

    #[derive(Clone, Debug)]
    pub struct SumBranch<const W: usize> {
        sums: SumLeaf<W>,
        tags: AffineTagBlock,
    }

    /// Affine updates and sums modulo 998244353. Use the default for unit weights.
    /// With `WEIGHTED = true`, keys are (sum, weight) and (a, b) maps sum to
    /// a * sum + b * weight. Weights are fixed and cost one extra word per lane.
    #[derive(Clone, Debug)]
    pub struct DaryAffineSumKernel<const WEIGHTED: bool = false>;

    macro_rules! impl_sum {
        ($weighted:literal,$n:expr,$key:ty,$encode:expr) => {
            impl DaryLazyKernel for DaryAffineSumKernel<$weighted> {
                const B: usize = B;
                const PAIRED_UPDATES: bool = true;
                type Key = $key;
                type EncodedKey = (u32, u32);
                type Output = M;
                type Action = (M, M);
                type State = ();
                type Summary = (u32, u32);
                type Tag = Affine;
                type Prepared = Affine;
                type Change = u32;
                type Leaf = SumLeaf<$n>;
                type Branch = SumBranch<$n>;
                fn new_state(_len: usize) {}
                fn encode(key: $key) -> Self::EncodedKey {
                    ($encode)(key)
                }
                fn decode(value: Self::Summary) -> M {
                    M::new_unchecked(value.0 % Mod::MOD)
                }
                fn unit() -> Self::Summary {
                    (0, 0)
                }
                fn tag_unit() -> Affine {
                    (1, 0)
                }
                fn combine(l: Self::Summary, r: Self::Summary) -> Self::Summary {
                    (mod_add(l.0, r.0), mod_add(l.1, r.1))
                }
                fn compose(old: Affine, later: Affine) -> Affine {
                    then(old, later)
                }
                fn prepare(
                    _state: &mut (),
                    (a, b): (M, M),
                    _range: Range<usize>,
                    _len: usize,
                    _branches: &[Vec<Self::Branch>],
                ) -> Affine {
                    (a.inner(), b.inner())
                }
                fn map(
                    _state: &(),
                    (sum, w): Self::Summary,
                    tag: Affine,
                    len: usize,
                ) -> Self::Summary {
                    let weight = if $weighted {
                        w
                    } else {
                        (len % Mod::MOD as usize) as u32
                    };
                    let mapped = sum as u64 * tag.0 as u64 + weight as u64 * tag.1 as u64;
                    ((mapped % Mod::MOD as u64) as u32, w)
                }
                fn repair(value: Self::Summary, change: u32) -> Self::Summary {
                    (change, value.1)
                }
                fn leaf(keys: impl Iterator<Item = Self::EncodedKey>) -> Self::Leaf {
                    SumLeaf::new(keys)
                }
                fn branch(values: &[Self::Summary]) -> Self::Branch {
                    SumBranch {
                        sums: SumLeaf::new(values.iter().copied()),
                        tags: AffineTagBlock::new(),
                    }
                }
                unsafe fn fold_leaf<const ISA: u8>(
                    _state: &(),
                    node: &Self::Leaf,
                    range: Range<usize>,
                ) -> Self::Summary {
                    // SAFETY: the caller guarantees ISA and the lane range.
                    unsafe { node.fold::<ISA>(range) }
                }
                unsafe fn fold_branch<const ISA: u8>(
                    _state: &(),
                    node: &Self::Branch,
                    range: Range<usize>,
                ) -> Self::Summary {
                    // SAFETY: branch sums use the same layout as leaves.
                    unsafe { node.sums.fold::<ISA>(range) }
                }
                #[inline]
                fn tag(node: &Self::Branch, lane: usize) -> Affine {
                    node.tags.get(lane)
                }
                unsafe fn edit_leaf<const ISA: u8>(
                    _state: &mut (),
                    node: &mut Self::Leaf,
                    len: usize,
                    range: Range<usize>,
                    action: &Affine,
                    carry: Affine,
                ) -> u32 {
                    // SAFETY: the caller guarantees ISA and the lane range.
                    let total =
                        unsafe { edit::<ISA, $n>(Some(node), None, 1, range, *action, carry) };
                    if !$weighted && len < B && carry.1 != 0 {
                        node.values[len..].fill(0);
                        return mod_sub(total, mul((B - len) as u32, carry.1));
                    }
                    total
                }
                #[inline(always)]
                unsafe fn edit_branch<const ISA: u8>(
                    _state: &mut (),
                    node: &mut Self::Branch,
                    len: usize,
                    width: usize,
                    full: Range<usize>,
                    edges: &[Option<(usize, u32)>; 2],
                    action: &Affine,
                    carry: Affine,
                ) -> u32 {
                    let mut total = if full.is_empty() && carry == Self::tag_unit() {
                        // SAFETY: the caller guarantees ISA and all B lanes are initialized.
                        unsafe { node.sums.fold::<ISA>(0..B) }.0
                    } else {
                        // SAFETY: the caller guarantees ISA and the lane range.
                        let mut total = unsafe {
                            edit::<ISA, $n>(
                                Some(&mut node.sums),
                                Some(&mut node.tags),
                                width,
                                full.clone(),
                                *action,
                                carry,
                            )
                        };
                        let complete = len >> width.trailing_zeros();
                        if !$weighted && complete < B && (full.end > complete || carry.1 != 0) {
                            // Uniform-width lanes counted the additive term even on padding.
                            let last = (len - 1) >> width.trailing_zeros();
                            if carry.1 != 0 && last + 1 < B {
                                node.sums.values[last + 1..].fill(0);
                                let pad = (B - last - 1) * width % Mod::MOD as usize;
                                total = mod_sub(total, mul(pad as u32, carry.1));
                            }
                            let add = if full.contains(&last) {
                                apply(carry.1, *action)
                            } else {
                                carry.1
                            };
                            let pad = width - (len - last * width);
                            let extra = mul((pad % Mod::MOD as usize) as u32, add);
                            node.sums.values[last] = mod_sub(node.sums.values[last], extra);
                            total = mod_sub(total, extra);
                        }
                        total
                    };
                    for &(lane, sum) in edges.iter().flatten() {
                        total = mod_add(mod_sub(total, node.sums.values[lane]), sum);
                        node.sums.values[lane] = sum;
                        node.tags.clear(lane);
                    }
                    total
                }
            }
        };
    }
    impl_sum!(false, 0, M, |x: M| (x.inner(), 0));
    impl_sum!(true, B, (M, M), |(s, w): (M, M)| (s.inner(), w.inner()));
}

#[codesnip::entry("DaryAffinePointKernel")]
pub use self::dary_affine_point_kernel::DaryAffinePointKernel;
#[codesnip::entry(
    "DaryAffinePointKernel",
    include("DaryDualSegmentTree", "_DarySumLeaf")
)]
mod dary_affine_point_kernel {
    use super::{DaryDualKernel, dary_affine_arithmetic::*, dary_sum_leaf::*};

    /// Affine range updates and point access modulo 998244353, without storing range sums.
    #[derive(Clone, Debug)]
    pub struct DaryAffinePointKernel;
    impl DaryDualKernel for DaryAffinePointKernel {
        const B: usize = B;
        type Key = M;
        type Value = u32;
        type Output = M;
        type Action = (M, M);
        type Tag = Affine;
        type Leaf = SumLeaf<0>;
        type Branch = AffineTagBlock;
        fn encode(key: M) -> u32 {
            key.inner()
        }
        fn decode(value: u32) -> M {
            M::new_unchecked(value.min(value.wrapping_sub(Mod::MOD)))
        }
        fn prepare((a, b): (M, M)) -> Affine {
            (a.inner(), b.inner())
        }
        fn unit() -> Affine {
            (1, 0)
        }
        fn compose(old: Affine, later: Affine) -> Affine {
            then(old, later)
        }
        fn apply(value: u32, tag: Affine) -> u32 {
            apply(value, tag)
        }
        fn leaf(values: impl Iterator<Item = u32>) -> Self::Leaf {
            SumLeaf::new(values.map(|x| (x, 0)))
        }
        fn branch() -> Self::Branch {
            AffineTagBlock::new()
        }
        #[inline]
        fn get(node: &Self::Leaf, lane: usize) -> u32 {
            node.values[lane]
        }
        #[inline]
        fn tag(node: &Self::Branch, lane: usize) -> Affine {
            node.get(lane)
        }
        unsafe fn edit_leaf<const ISA: u8>(
            node: &mut Self::Leaf,
            _len: usize,
            range: Range<usize>,
            action: Affine,
            carry: Affine,
        ) {
            // SAFETY: the caller guarantees ISA and the lane range.
            unsafe { edit::<ISA, 0>(Some(node), None, 1, range, action, carry) };
        }
        unsafe fn set_leaf<const ISA: u8>(
            node: &mut Self::Leaf,
            len: usize,
            lane: usize,
            value: u32,
            carry: Affine,
        ) {
            if carry != Self::unit() {
                // SAFETY: the caller guarantees ISA and the lane.
                unsafe { Self::edit_leaf::<ISA>(node, len, 0..0, Self::unit(), carry) };
            }
            node.values[lane] = value;
        }
        #[inline(always)]
        unsafe fn edit_branch<const ISA: u8>(
            node: &mut Self::Branch,
            _len: usize,
            update: Option<(Range<usize>, Affine)>,
            edges: &[Option<usize>; 2],
            carry: Affine,
        ) {
            if update.is_some() || carry != Self::unit() {
                let (full, action) = update.unwrap_or((0..0, Self::unit()));
                // SAFETY: the caller guarantees ISA and the lane range.
                unsafe { edit::<ISA, 0>(None, Some(node), 1, full, action, carry) };
            }
            for &lane in edges.iter().flatten() {
                node.clear(lane);
            }
        }
    }
}

#[codesnip::entry("DaryAssignCompositeKernel")]
pub use self::dary_assign_composite_kernel::DaryAssignCompositeKernel;

#[codesnip::entry(
    "DaryAssignCompositeKernel",
    include("DaryLazySegmentTree", "_DaryCompositeLeaf")
)]
mod dary_assign_composite_kernel {
    #[cfg(target_arch = "x86_64")]
    use super::bitrev_vector;
    use super::{
        CompositeLeaf, DaryLazyKernel, MIntBase, MIntConvert, dary_affine_arithmetic::*,
        dary_composite_leaf,
    };
    #[repr(C, align(64))]
    #[derive(Clone, Debug)]
    pub struct CompositeBranch {
        values: CompositeLeaf,
        tags: [u32; B],
    }

    /// Per-tree power records shared by live assignment tags.
    #[derive(Clone, Debug)]
    pub struct AssignmentPowerStore {
        powers: Vec<Affine>,
        free: Vec<u32>,
        live: Vec<bool>,
        width: usize,
        lasting: bool,
    }

    /// Range assignment and ordered affine composition modulo 998244353.
    /// Cached powers are reclaimed by scanning stored tags; this cost is amortized across updates.
    #[derive(Clone, Debug)]
    pub struct DaryAssignCompositeKernel;

    impl DaryLazyKernel for DaryAssignCompositeKernel {
        const FOLD_UPWARD: bool = false;
        const PAIRED_UPDATES: bool = true;
        const B: usize = B;
        type Key = (M, M);
        type EncodedKey = Affine;
        type Output = (M, M);
        type Action = (M, M);
        type State = AssignmentPowerStore;
        fn new_state(len: usize) -> AssignmentPowerStore {
            AssignmentPowerStore::new(len)
        }

        fn encode((a, b): (M, M)) -> Affine {
            (
                <Mod as MIntConvert<_>>::from(a.inner()),
                <Mod as MIntConvert<_>>::from(b.inner()),
            )
        }
        fn decode((a, b): Affine) -> (M, M) {
            (
                M::new_unchecked(Mod::mod_inner(a)),
                M::new_unchecked(Mod::mod_inner(b)),
            )
        }
        type Summary = Affine;
        type Tag = u32;
        type Prepared = u32;
        type Change = Affine;
        type Leaf = CompositeLeaf;
        type Branch = CompositeBranch;

        fn unit() -> Affine {
            (ONE, 0)
        }
        fn tag_unit() -> Self::Tag {
            0
        }
        fn combine(left: Affine, right: Affine) -> Affine {
            compose(left, right)
        }
        fn compose(old: Self::Tag, later: Self::Tag) -> Self::Tag {
            if later != 0 { later } else { old }
        }
        fn prepare(
            state: &mut AssignmentPowerStore,
            action: (M, M),
            range: Range<usize>,
            _len: usize,
            branches: &[Vec<CompositeBranch>],
        ) -> u32 {
            state.insert(
                Self::encode(action),
                range.len(),
                branches
                    .iter()
                    .flatten()
                    .flat_map(|node| node.tags.iter().copied()),
            )
        }
        fn finish(state: &mut AssignmentPowerStore, action: u32) {
            state.finish(action);
        }

        fn map(state: &AssignmentPowerStore, value: Affine, tag: u32, len: usize) -> Affine {
            if tag == 0 {
                value
            } else {
                state.power(tag, len)
            }
        }
        fn constant(state: &AssignmentPowerStore, tag: u32, len: usize) -> Option<Affine> {
            (tag != 0).then(|| state.power(tag, len))
        }
        fn repair(_value: Affine, change: Affine) -> Affine {
            change
        }
        fn leaf(keys: impl Iterator<Item = Affine>) -> CompositeLeaf {
            dary_composite_leaf::leaf(keys)
        }
        fn branch(values: &[Affine]) -> CompositeBranch {
            CompositeBranch {
                values: Self::leaf(values.iter().copied()),
                tags: [0; B],
            }
        }
        unsafe fn fold_leaf<const ISA: u8>(
            _state: &AssignmentPowerStore,
            node: &CompositeLeaf,
            range: Range<usize>,
        ) -> Affine {
            // SAFETY: the caller guarantees ISA and a valid range.
            unsafe { dary_composite_leaf::fold::<ISA>(node, range) }
        }
        unsafe fn fold_branch<const ISA: u8>(
            state: &AssignmentPowerStore,
            node: &CompositeBranch,
            range: Range<usize>,
        ) -> Affine {
            // SAFETY: the caller guarantees ISA and a valid child range.
            unsafe { Self::fold_leaf::<ISA>(state, &node.values, range) }
        }
        #[inline]
        fn tag(node: &CompositeBranch, lane: usize) -> Self::Tag {
            node.tags[lane]
        }
        unsafe fn edit_leaf<const ISA: u8>(
            state: &mut AssignmentPowerStore,
            node: &mut CompositeLeaf,
            len: usize,
            range: Range<usize>,
            action: &u32,
            carry: u32,
        ) -> Affine {
            if len < B && carry != 0 {
                for (i, &lane) in REV[..len].iter().enumerate() {
                    let tag = if range.contains(&i) { *action } else { carry };
                    (node.mul[lane], node.add[lane]) = state.step(tag, 0);
                }
                // SAFETY: padding remains the identity and the caller guarantees ISA.
                return unsafe { dary_composite_leaf::refold::<ISA>(node) };
            }
            let previous = (carry != 0).then(|| state.step(carry, 0));
            let value = state.step(*action, 0);
            // SAFETY: the caller guarantees ISA and a valid leaf range.
            unsafe { node.assign::<ISA>(None, range, value, previous, *action, carry, &[None; 2]) }
        }
        #[inline(always)]
        unsafe fn edit_branch<const ISA: u8>(
            state: &mut AssignmentPowerStore,
            node: &mut CompositeBranch,
            len: usize,
            width: usize,
            mut full: Range<usize>,
            edges: &[Option<(usize, Affine)>; 2],
            action: &u32,
            carry: u32,
        ) -> Affine {
            let shift = width.trailing_zeros() as usize;
            let complete = len >> shift;
            if !full.is_empty() {
                state.retain();
            }
            // Materialize a carry on a short block without assigning the padding.
            if complete < B && carry != 0 {
                let (a, b) = state.step(carry, shift);
                for &lane in &REV[..complete] {
                    node.values.mul[lane] = a;
                    node.values.add[lane] = b;
                }
                node.tags[..complete].fill(carry);
            }
            if complete < B && (full.end > complete || carry != 0) {
                // Only the short child needs a power other than the common one.
                let tag = if full.end > complete && !full.is_empty() {
                    full.end = complete;
                    *action
                } else {
                    carry
                };
                if tag != 0 && len & (width - 1) != 0 {
                    let lane = REV[complete];
                    (node.values.mul[lane], node.values.add[lane]) =
                        state.power(tag, len - complete * width);
                    node.tags[complete] = tag;
                }
            }
            let previous = (complete == B && carry != 0).then(|| state.step(carry, shift));
            if len <= 2 * width {
                for i in full {
                    let lane = REV[i];
                    (node.values.mul[lane], node.values.add[lane]) = state.step(*action, shift);
                    node.tags[i] = *action;
                }
                node.values.repair_edges(Some(&mut node.tags), edges);
                let value = |i: usize| (node.values.mul[REV[i]], node.values.add[REV[i]]);
                return compose(value(0), value(1));
            }
            let value = if full.is_empty() {
                (ONE, 0)
            } else {
                state.step(*action, shift)
            };
            // SAFETY: the caller guarantees ISA and valid child ranges.
            unsafe {
                node.values.assign::<ISA>(
                    Some(&mut node.tags),
                    full,
                    value,
                    previous,
                    *action,
                    carry,
                    edges,
                )
            }
        }
    }

    impl AssignmentPowerStore {
        fn new(len: usize) -> Self {
            // A stored tag can cover at most one child of the root.
            let mut width = 1;
            let mut slots = 0;
            let mut count = len.div_ceil(B);
            while count > 1 {
                count = count.div_ceil(B);
                slots += count * B;
                width += B.trailing_zeros() as usize;
            }
            // A sweep leaves more than slots free records, even when every tag is live.
            let capacity = 2 * slots + 2;
            assert!(u32::try_from(capacity).is_ok());
            Self {
                powers: vec![(ONE, 0); capacity * width],
                free: (1..capacity as u32).rev().collect(),
                live: vec![false; capacity],
                width,
                lasting: false,
            }
        }

        fn insert(&mut self, value: Affine, len: usize, tags: impl Iterator<Item = u32>) -> u32 {
            if self.free.is_empty() {
                self.live.fill(false);
                for tag in tags {
                    self.live[tag as usize] = true;
                }
                self.free.extend(
                    (1..self.live.len())
                        .rev()
                        .filter(|&i| !self.live[i])
                        .map(|i| i as u32),
                );
            }
            let tag = self.free.pop().expect("live tag capacity");
            self.lasting = false;
            let start = tag as usize * self.width;
            let record = &mut self.powers[start..][..self.width.min(len.ilog2() as usize + 1)];
            let mut power = value;
            record[0] = power;
            for next in &mut record[1..] {
                let (a, b) = power;
                power = (mod_mul(a, a), mod_mul(mod_add(a, ONE), b));
                *next = power;
            }
            tag
        }

        fn retain(&mut self) {
            self.lasting = true;
        }

        fn finish(&mut self, tag: u32) {
            if !self.lasting {
                self.free.push(tag);
            }
        }

        fn step(&self, tag: u32, shift: usize) -> Affine {
            self.powers[tag as usize * self.width + shift]
        }

        fn power(&self, tag: u32, mut count: usize) -> Affine {
            if count == 0 {
                return (ONE, 0);
            }
            let start = tag as usize * self.width;
            let mut value = self.powers[start + count.trailing_zeros() as usize];
            count &= count - 1;
            while count != 0 {
                value = compose(value, self.powers[start + count.trailing_zeros() as usize]);
                count &= count - 1;
            }
            value
        }
    }

    impl CompositeLeaf {
        // The caller guarantees ISA, a range within the block and valid edge lanes.
        #[allow(clippy::too_many_arguments)] // Keeps the update and boundary repairs in one reduction.
        unsafe fn assign<const ISA: u8>(
            &mut self,
            mut tags: Option<&mut [u32; B]>,
            range: Range<usize>,
            value: Affine,
            carry: Option<Affine>,
            action_tag: u32,
            carry_tag: u32,
            edges: &[Option<(usize, Affine)>; 2],
        ) -> Affine {
            #[cfg(target_arch = "x86_64")]
            if ISA != 0 {
                // SAFETY: the caller guarantees ISA and valid child ranges.
                unsafe {
                    return assign_vector::assign::<ISA>(
                        self, tags, range, value, carry, action_tag, carry_tag, edges,
                    );
                }
            }
            if let Some((mul, add)) = carry {
                self.mul.fill(mul);
                self.add.fill(add);
                if let Some(tags) = &mut tags {
                    tags.fill(carry_tag);
                }
            }
            for lane in range.clone() {
                self.mul[REV[lane]] = value.0;
                self.add[REV[lane]] = value.1;
            }
            if let Some(tags) = &mut tags {
                tags[range].fill(action_tag);
            }
            self.repair_edges(tags, edges);
            // SAFETY: the caller guarantees the features for ISA.
            unsafe { dary_composite_leaf::refold::<ISA>(self) }
        }

        fn repair_edges(
            &mut self,
            mut tags: Option<&mut [u32; B]>,
            edges: &[Option<(usize, Affine)>; 2],
        ) {
            for &(lane, (a, b)) in edges.iter().flatten() {
                self.mul[REV[lane]] = a;
                self.add[REV[lane]] = b;
                if let Some(tags) = &mut tags {
                    tags[lane] = 0;
                }
            }
        }
    }

    #[cfg(target_arch = "x86_64")]
    #[allow(clippy::too_many_arguments)] // Each backend receives the same fused update parameters.
    mod assign_vector {
        use super::*;
        use std::arch::x86_64::*;

        // The caller must support ISA and supply a range within the block.
        pub unsafe fn assign<const ISA: u8>(
            node: &mut CompositeLeaf,
            tags: Option<&mut [u32; B]>,
            range: Range<usize>,
            value: Affine,
            carry: Option<Affine>,
            action_tag: u32,
            carry_tag: u32,
            edges: &[Option<(usize, Affine)>; 2],
        ) -> Affine {
            // SAFETY: the caller selected ISA for this CPU and passed valid lanes.
            unsafe {
                if ISA == 1 {
                    avx2(
                        node, tags, range, value, carry, action_tag, carry_tag, edges,
                    )
                } else {
                    avx512(
                        node, tags, range, value, carry, action_tag, carry_tag, edges,
                    )
                }
            }
        }

        #[inline]
        #[target_feature(enable = "avx2")]
        fn expand256(mask: u16, base: usize) -> __m256i {
            let bits = _mm256_setr_epi32(1, 2, 4, 8, 16, 32, 64, 128);
            let selected = _mm256_and_si256(_mm256_set1_epi32((mask >> base) as i32), bits);
            _mm256_cmpeq_epi32(selected, bits)
        }

        macro_rules! assign_packed {
            ($name:ident, $features:literal, $lanes:literal, $set:ident, $load:ident, $store:ident,
             $mask:expr, $blend:expr, $reduce:expr) => {
                #[inline]
                #[target_feature(enable = $features)]
                fn $name(
                    node: &mut CompositeLeaf,
                    mut tags: Option<&mut [u32; B]>,
                    range: Range<usize>,
                    value: Affine,
                    carry: Option<Affine>,
                    action_tag: u32,
                    carry_tag: u32,
                    edges: &[Option<(usize, Affine)>; 2],
                ) -> Affine {
                    let selected = PREFIX_MASK[range.end] ^ PREFIX_MASK[range.start];
                    let tag_selected = ((1u32 << range.end) - (1u32 << range.start)) as u16;
                    let a = $set(value.0 as i32);
                    let b = $set(value.1 as i32);
                    let tag = $set(action_tag as i32);
                    let mut all_a = [$set(0); B / $lanes];
                    let mut all_b = all_a;
                    for base in (0..B).step_by($lanes) {
                        let selected = ($mask)(selected, base);
                        let pa = node.mul.as_mut_ptr().wrapping_add(base).cast();
                        let pb = node.add.as_mut_ptr().wrapping_add(base).cast();
                        let (mut x, mut y) = if let Some((a, b)) = carry {
                            ($set(a as i32), $set(b as i32))
                        } else {
                            // SAFETY: each array contains a complete vector from base.
                            unsafe { ($load(pa), $load(pb)) }
                        };
                        x = ($blend)(x, a, selected);
                        y = ($blend)(y, b, selected);
                        for &(lane, (a, b)) in edges.iter().flatten() {
                            let selected = ($mask)(1 << REV[lane], base);
                            x = ($blend)(x, $set(a as i32), selected);
                            y = ($blend)(y, $set(b as i32), selected);
                        }
                        // SAFETY: both vectors are within their respective B lanes.
                        unsafe {
                            $store(pa, x);
                            $store(pb, y);
                        }
                        all_a[base / $lanes] = x;
                        all_b[base / $lanes] = y;
                        if let Some(tags) = &mut tags {
                            let p = tags.as_mut_ptr().wrapping_add(base).cast();
                            let old = if carry.is_some() {
                                $set(carry_tag as i32)
                            } else {
                                // SAFETY: tags contain B lanes.
                                unsafe { $load(p) }
                            };
                            // SAFETY: the same vector is writable.
                            unsafe { $store(p, ($blend)(old, tag, ($mask)(tag_selected, base))) };
                        }
                    }
                    if let Some(tags) = tags {
                        for &(lane, _) in edges.iter().flatten() {
                            tags[lane] = 0;
                        }
                    }
                    ($reduce)(all_a, all_b)
                }
            };
        }

        assign_packed!(
            avx2,
            "avx2",
            8,
            _mm256_set1_epi32,
            _mm256_loadu_si256,
            _mm256_storeu_si256,
            expand256,
            _mm256_blendv_epi8,
            bitrev_vector::reduce256
        );
        assign_packed!(
            avx512,
            "avx512f",
            16,
            _mm512_set1_epi32,
            _mm512_loadu_si512,
            _mm512_storeu_si512,
            |mask, _| mask,
            |left, right, mask| _mm512_mask_blend_epi32(mask, left, right),
            |[a]: [__m512i; 1], [b]: [__m512i; 1]| bitrev_vector::reduce512(a, b)
        );
    }
}

#[codesnip::entry("DaryInvertibleCompositeKernel")]
pub use self::dary_invertible_composite_kernel::{
    AffineFraction, DaryInvertibleCompositeKernel, InvertibleAffine, InvertibleAffineBlock,
    InvertibleAffineValue,
};

#[codesnip::entry(
    "DaryInvertibleCompositeKernel",
    include("DarySegmentTree", "_DaryAffineArithmetic", "montgomery_simd")
)]
mod dary_invertible_composite_kernel {
    #[cfg(target_arch = "x86_64")]
    use super::montgomery_simd;
    use super::{
        DarySegmentGroup, DarySegmentKernel, MIntBase, MIntConvert, dary_affine_arithmetic::*,
    };
    #[inline]
    fn canonical(x: u32) -> u32 {
        if x >= Mod::MOD { x - Mod::MOD } else { x }
    }
    fn invert_affine(x: u32) -> u32 {
        Mod::mod_inv(canonical(x))
    }
    #[inline(always)]
    fn invert_affine_products<const N: usize>(products: &mut [u32]) {
        let mut before = [ONE; N];
        let mut product = ONE;
        for (i, &x) in products.iter().enumerate() {
            before[i] = product;
            product = mod_mul(product, x);
        }
        let mut inverse = invert_affine(product);
        for i in (0..products.len()).rev() {
            let next = mod_mul(inverse, products[i]);
            products[i] = mod_mul(inverse, before[i]);
            inverse = next;
        }
    }
    fn invert_affine_batch(values: &mut [u32]) {
        if values.is_empty() {
            return;
        }
        if values.len() <= 32 {
            invert_affine_products::<32>(values);
            return;
        }
        let mut prefixes = vec![0; values.len()];
        #[cfg(target_arch = "x86_64")]
        {
            use super::{SimdBackend, simd_backend};
            // SAFETY: detection covers the selected features; prefixes matches values in length.
            unsafe {
                match simd_backend() {
                    SimdBackend::Avx512 => {
                        invertible_vector::invert512(values, &mut prefixes);
                        return;
                    }
                    SimdBackend::Avx2 => {
                        invertible_vector::invert256(values, &mut prefixes);
                        return;
                    }
                    _ => {}
                }
            }
        }
        let mut product = [ONE; 16];
        for (chunk, prefix) in values.chunks(16).zip(prefixes.chunks_mut(16)) {
            for ((p, &value), before) in product.iter_mut().zip(chunk).zip(prefix) {
                *before = *p;
                *p = mod_mul(*p, value);
            }
        }
        invert_affine_products::<16>(&mut product);
        for (chunk, prefix) in values.chunks_mut(16).zip(prefixes.chunks(16)).rev() {
            for ((p, value), &before) in product.iter_mut().zip(chunk).zip(prefix) {
                let inverse = mod_mul(*p, before);
                *p = mod_mul(*p, *value);
                *value = inverse;
            }
        }
    }
    /// An affine map modulo 998244353 with a nonzero multiplier.
    #[derive(Clone, Copy, Debug)]
    pub struct InvertibleAffine(u32, u32, u32);
    impl InvertibleAffine {
        pub fn new(a: M, b: M) -> Self {
            assert_ne!(a.inner(), 0);
            Self(<Mod as MIntConvert<u32>>::from(a.inner()), b.inner(), 0)
        }
        /// Caches inverses for later construction and point updates.
        pub fn prepare(keys: &mut [Self]) {
            // Chunks keep the two temporary arrays in the cache.
            for keys in keys.chunks_mut(8192) {
                let mut inverse: Vec<_> = keys.iter().map(|key| key.0).collect();
                invert_affine_batch(&mut inverse);
                for (key, inverse) in keys.iter_mut().zip(inverse) {
                    key.2 = inverse;
                }
            }
        }
    }
    /// An affine composition whose final division may be evaluated in a batch.
    #[derive(Clone, Copy, Debug)]
    pub struct AffineFraction(u32, u32, u32);
    impl AffineFraction {
        pub fn apply(self, x: M) -> M {
            M::new_unchecked(canonical(mod_mul(
                mod_sub(mod_mul(self.2, x.inner()), self.1),
                invert_affine(self.0),
            )))
        }
        /// Evaluates each composition at its paired argument, sharing the inversion work.
        pub fn apply_many(values: impl IntoIterator<Item = (Self, M)>) -> Vec<M> {
            let values = values.into_iter();
            let capacity = values.size_hint().0;
            let mut nums = Vec::with_capacity(capacity);
            let mut dens = Vec::with_capacity(capacity);
            for (value, x) in values {
                nums.push(mod_sub(mod_mul(value.2, x.inner()), value.1));
                dens.push(value.0);
            }
            invert_affine_batch(&mut dens);
            nums.into_iter()
                .zip(dens)
                .map(|(a, b)| M::new_unchecked(canonical(mod_mul(a, b))))
                .collect()
        }
    }

    #[derive(Clone, Copy, Debug)]
    pub struct InvertibleAffineValue(u32, u32, u32, u32);

    #[derive(Clone, Debug)]
    #[repr(C, align(64))]
    pub struct InvertibleAffineBlock {
        a: [u32; B],
        b: [u32; B],
        raw: [u32; B],
    }
    /// Ordered compositions of affine maps with nonzero multipliers modulo 998244353.
    #[derive(Clone, Debug)]
    pub struct DaryInvertibleCompositeKernel;
    impl DarySegmentKernel for DaryInvertibleCompositeKernel {
        const B: usize = B;
        type Key = InvertibleAffine;
        type Value = InvertibleAffineValue;
        type Output = AffineFraction;
        type Change = (u32, u32);
        type Block = InvertibleAffineBlock;
        fn encode(InvertibleAffine(a, b, c): InvertibleAffine) -> InvertibleAffineValue {
            let inverse = if c == 0 { invert_affine(a) } else { c };
            InvertibleAffineValue(inverse, mod_sub(0, mod_mul(inverse, b)), ONE, a)
        }
        fn decode(v: InvertibleAffineValue) -> AffineFraction {
            AffineFraction(v.0, v.1, v.2)
        }
        fn unit() -> InvertibleAffineValue {
            InvertibleAffineValue(ONE, 0, ONE, ONE)
        }
        fn combine(l: InvertibleAffineValue, r: InvertibleAffineValue) -> InvertibleAffineValue {
            let a = if l.0 == ONE {
                r.0
            } else if r.0 == ONE {
                l.0
            } else {
                mod_mul(l.0, r.0)
            };
            let b = mod_add(
                if l.0 == ONE { r.1 } else { mod_mul(l.0, r.1) },
                if r.2 == ONE { l.1 } else { mod_mul(l.1, r.2) },
            );
            let d = if l.2 == ONE {
                r.2
            } else if r.2 == ONE {
                l.2
            } else {
                mod_mul(l.2, r.2)
            };
            InvertibleAffineValue(a, b, d, 0)
        }
        fn block(input: impl Iterator<Item = InvertibleAffineValue>) -> InvertibleAffineBlock {
            let mut node = InvertibleAffineBlock {
                a: [ONE; B],
                b: [0; B],
                raw: [ONE; B],
            };
            let mut invalid = false;
            let mut prefix = (ONE, 0);
            let mut len = 0;
            for (i, v) in input.enumerate() {
                prefix = compose(Self::inverse_coefficients(v), prefix);
                (node.a[i], node.b[i]) = prefix;
                node.raw[i] = v.3;
                invalid |= v.3 == 0;
                len = i + 1;
            }
            node.a[len..].fill(prefix.0);
            node.b[len..].fill(prefix.1);
            if invalid {
                node.raw[B - 1] |= 1 << 31;
            }
            node
        }
        fn get(node: &InvertibleAffineBlock, lane: usize) -> InvertibleAffineValue {
            // SAFETY: ISA 0 uses the portable path and get requires a valid lane.
            unsafe { Self::fold::<0>(node, lane..lane + 1) }
        }
        fn repair_value(v: InvertibleAffineValue, (a, b): (u32, u32)) -> InvertibleAffineValue {
            InvertibleAffineValue(
                mod_mul(a, v.0),
                mod_add(
                    mod_mul(a, v.1),
                    if v.2 == ONE { b } else { mod_mul(b, v.2) },
                ),
                v.2,
                0,
            )
        }
        unsafe fn fold<const ISA: u8>(
            node: &InvertibleAffineBlock,
            r: Range<usize>,
        ) -> InvertibleAffineValue {
            if r.is_empty() {
                return Self::unit();
            }
            if r.start == 0 {
                return InvertibleAffineValue(node.a[r.end - 1], node.b[r.end - 1], ONE, 0);
            }
            InvertibleAffineValue(
                node.a[r.end - 1],
                mod_sub(node.b[r.end - 1], node.b[r.start - 1]),
                node.a[r.start - 1],
                0,
            )
        }
        unsafe fn update<const ISA: u8>(
            node: &mut InvertibleAffineBlock,
            lane: usize,
            value: InvertibleAffineValue,
        ) -> Option<(u32, u32)> {
            let old = Self::raw_a(node, lane);
            let delta = Self::forward_multiplier(value);
            let (a, b) = Self::inverse_coefficients(value);
            let shift = mul_sum(node.a[lane], b, mod_sub(ONE, a), node.b[lane]);
            // SAFETY: the caller guarantees ISA and a valid lane.
            unsafe { Self::transform::<ISA>(node, lane, a, shift) };
            Self::set_raw(node, lane, mod_mul(delta, old));
            Some((a, shift))
        }
        unsafe fn replace<const ISA: u8>(
            node: &mut InvertibleAffineBlock,
            lane: usize,
            value: InvertibleAffineValue,
        ) -> Option<(u32, u32)> {
            let old = Self::raw_a(node, lane);
            let new = Self::forward_multiplier(value);
            let (inverse, inverse_b) = Self::inverse_coefficients(value);
            let a = mod_mul(old, inverse);
            let (before_a, before_b) = if lane == 0 {
                (ONE, 0)
            } else {
                (node.a[lane - 1], node.b[lane - 1])
            };
            let shift = mod_add(
                before_b,
                mul_sum(before_a, inverse_b, mod_sub(0, a), node.b[lane]),
            );
            // SAFETY: the caller guarantees ISA and a valid lane.
            unsafe { Self::transform::<ISA>(node, lane, a, shift) };
            Self::set_raw(node, lane, new);
            Some((a, shift))
        }
        unsafe fn repair<const ISA: u8>(
            node: &mut InvertibleAffineBlock,
            lane: usize,
            (a, b): (u32, u32),
        ) -> Option<(u32, u32)> {
            let shift = if lane == 0 {
                b
            } else {
                mul_sum(node.a[lane - 1], b, mod_sub(ONE, a), node.b[lane - 1])
            };
            // SAFETY: the caller guarantees ISA and a valid lane.
            unsafe { Self::transform::<ISA>(node, lane, a, shift) };
            node.raw[B - 1] |= 1 << 31;
            Some((a, shift))
        }
    }
    impl DarySegmentGroup for DaryInvertibleCompositeKernel {
        fn inverse(
            InvertibleAffineValue(a, b, d, raw): InvertibleAffineValue,
        ) -> InvertibleAffineValue {
            // `raw` is the reciprocal of `a`, so the denominator stays one.
            if raw != 0 {
                InvertibleAffineValue(raw, mod_sub(0, mod_mul(raw, b)), ONE, a)
            } else {
                InvertibleAffineValue(d, mod_sub(0, b), a, 0)
            }
        }
    }
    impl DaryInvertibleCompositeKernel {
        #[inline]
        fn inverse_coefficients(value: InvertibleAffineValue) -> Affine {
            if value.2 == ONE {
                (value.0, value.1)
            } else {
                let inverse = invert_affine(value.2);
                (mod_mul(value.0, inverse), mod_mul(value.1, inverse))
            }
        }

        fn forward_multiplier(v: InvertibleAffineValue) -> u32 {
            let ia = if v.3 != 0 { v.3 } else { invert_affine(v.0) };
            if v.2 == ONE { ia } else { mod_mul(v.2, ia) }
        }
        fn raw_a(node: &InvertibleAffineBlock, lane: usize) -> u32 {
            if node.raw[B - 1] >> 31 == 0 {
                node.raw[lane]
            } else {
                Self::forward_multiplier(Self::get(node, lane))
            }
        }
        fn set_raw(node: &mut InvertibleAffineBlock, lane: usize, a: u32) {
            let invalid = node.raw[B - 1] & (1 << 31);
            node.raw[lane] = a;
            node.raw[B - 1] |= invalid;
        }
        unsafe fn transform<const ISA: u8>(
            node: &mut InvertibleAffineBlock,
            lane: usize,
            a: u32,
            b: u32,
        ) {
            #[cfg(target_arch = "x86_64")]
            if ISA == 1 {
                // SAFETY: the caller guarantees AVX2.
                unsafe { invertible_vector::edit256(node, lane, a, b) };
                return;
            } else if ISA == 2 {
                // SAFETY: the caller guarantees AVX-512F.
                unsafe { invertible_vector::edit512(node, lane, a, b) };
                return;
            }
            for i in lane..B {
                node.a[i] = mod_mul(a, node.a[i]);
                node.b[i] = mod_add(mod_mul(a, node.b[i]), b);
            }
        }
    }
    #[cfg(target_arch = "x86_64")]
    mod invertible_vector {
        use super::montgomery_simd::*;
        use super::*;
        use std::arch::x86_64::*;
        macro_rules! transform_suffix {
            ($name:ident, $features:literal, $lanes:literal, $set:ident, $load:ident, $store:ident,
             $add:ident, $mul:ident, $add_mod:ident, $mask:expr, $blend:expr) => {
                #[target_feature(enable = $features)]
                pub fn $name(node: &mut InvertibleAffineBlock, lane: usize, a: u32, b: u32) {
                    let p = $set(Mod::MOD as i32);
                    let p2 = $add(p, p);
                    let ar = $set(a.wrapping_mul(Mod::R) as i32);
                    let av = $set(a as i32);
                    let bv = $set(b as i32);
                    for base in (0..B).step_by($lanes) {
                        let mask = ($mask)(lane, base);
                        // SAFETY: both arrays contain a full vector at every base.
                        unsafe {
                            let pa = node.a.as_mut_ptr().add(base).cast();
                            let pb = node.b.as_mut_ptr().add(base).cast();
                            let x = $load(pa);
                            let y = $load(pb);
                            let nx = $mul(x, av, ar, p);
                            let ny = $add_mod($mul(y, av, ar, p), bv, p2);
                            $store(pa, ($blend)(x, nx, mask));
                            $store(pb, ($blend)(y, ny, mask));
                        }
                    }
                }
            };
        }
        transform_suffix!(
            edit256,
            "avx2",
            8,
            _mm256_set1_epi32,
            _mm256_loadu_si256,
            _mm256_storeu_si256,
            _mm256_add_epi32,
            montgomery_mul_256_fixed,
            add_mod_256,
            |lane, base| {
                let lanes = _mm256_add_epi32(
                    _mm256_setr_epi32(0, 1, 2, 3, 4, 5, 6, 7),
                    _mm256_set1_epi32(base as i32),
                );
                _mm256_cmpgt_epi32(lanes, _mm256_set1_epi32(lane as i32 - 1))
            },
            _mm256_blendv_epi8
        );
        transform_suffix!(
            edit512,
            "avx512f",
            16,
            _mm512_set1_epi32,
            _mm512_loadu_si512,
            _mm512_storeu_si512,
            _mm512_add_epi32,
            montgomery_mul_512_fixed,
            add_mod_512,
            |lane, _| (u32::from(u16::MAX) << lane) as u16,
            |left, right, mask| _mm512_mask_blend_epi32(mask, left, right)
        );
        macro_rules! invert_batches {
            ($name:ident, $features:literal, $lanes:literal, $chains:literal,
             $splat:ident, $load:ident, $store:ident, $mul:ident) => {
                #[target_feature(enable = $features)]
                pub unsafe fn $name(values: &mut [u32], prefix: &mut [u32]) {
                    const WIDTH: usize = $lanes * $chains;
                    let full = values.len() / WIDTH * WIDTH;
                    let tail = values.len() - full;
                    let p = $splat(Mod::MOD as i32);
                    let inv = $splat(Mod::R as i32);
                    let mut product = [$splat(ONE as i32); $chains];
                    // SAFETY: each access is inside a complete block of both input and prefix arrays.
                    unsafe {
                        for base in (0..full).step_by(WIDTH) {
                            for (chain, product) in product.iter_mut().enumerate() {
                                let at = base + chain * $lanes;
                                let x = $load(values.as_ptr().add(at).cast());
                                $store(prefix.as_mut_ptr().add(at).cast(), *product);
                                *product = $mul(*product, x, inv, p);
                            }
                        }
                    }

                    let mut last = [ONE; WIDTH];
                    last[..tail].copy_from_slice(&values[full..]);
                    let mut before = [0; WIDTH];
                    let mut totals = [0; WIDTH];
                    // SAFETY: last, before, and totals each contain WIDTH elements.
                    unsafe {
                        for (chain, product) in product.iter().copied().enumerate() {
                            let at = chain * $lanes;
                            $store(before.as_mut_ptr().add(at).cast(), product);
                            let x = $load(last.as_ptr().add(at).cast());
                            $store(totals.as_mut_ptr().add(at).cast(), $mul(product, x, inv, p));
                        }
                    }
                    invert_affine_products::<WIDTH>(&mut totals);
                    for i in 0..tail {
                        let value = values[full + i];
                        values[full + i] = mod_mul(totals[i], before[i]);
                        totals[i] = mod_mul(totals[i], value);
                    }
                    // SAFETY: totals has WIDTH elements, and every loop access is within a full block.
                    unsafe {
                        for (chain, product) in product.iter_mut().enumerate() {
                            *product = $load(totals.as_ptr().add(chain * $lanes).cast());
                        }

                        for base in (0..full).step_by(WIDTH).rev() {
                            for (chain, product) in product.iter_mut().enumerate() {
                                let at = base + chain * $lanes;
                                let x = $load(values.as_ptr().add(at).cast());
                                let before = $load(prefix.as_ptr().add(at).cast());
                                let out = $mul(*product, before, inv, p);
                                *product = $mul(*product, x, inv, p);
                                $store(values.as_mut_ptr().add(at).cast(), out);
                            }
                        }
                    }
                }
            };
        }

        invert_batches!(
            invert256,
            "avx2",
            8,
            2,
            _mm256_set1_epi32,
            _mm256_loadu_si256,
            _mm256_storeu_si256,
            montgomery_mul_256
        );
        invert_batches!(
            invert512,
            "avx512f",
            16,
            2,
            _mm512_set1_epi32,
            _mm512_loadu_si512,
            _mm512_storeu_si512,
            montgomery_mul_512
        );
    }
}

#[cfg(test)]
mod tests {
    use super::{
        AffineFraction, DaryInvertibleCompositeKernel, InvertibleAffine,
        dary_affine_arithmetic::{
            B, M, Mod, MontgomeryReduction32, ONE, compose, mod_add, mod_mul, mod_sub, mul_sum,
        },
        dary_composite_leaf,
        dary_sum_leaf::{AffineTagBlock, SumLeaf, edit},
    };
    use crate::{
        data_structure::{DarySegmentKernel, DarySegmentTree},
        tools::Xorshift,
    };

    #[test]
    fn test_invertible_composite() {
        let modulus = 998_244_353u64;
        let mut rng = Xorshift::default();
        for n in (0..=65).chain([255, 256, 257, 4095, 4096, 4097, 8191, 8192, 8193]) {
            let mut values: Vec<_> = (0..n)
                .map(|i| {
                    (
                        if i % 3 == 0 {
                            1
                        } else {
                            rng.rand(modulus - 1) + 1
                        },
                        if i % 3 == 0 {
                            modulus - 1
                        } else {
                            rng.rand(modulus)
                        },
                    )
                })
                .collect();
            let mut keys: Vec<_> = values
                .iter()
                .map(|&(a, b)| InvertibleAffine::new(M::from(a), M::from(b)))
                .collect();
            InvertibleAffine::prepare(&mut keys);
            let mut tree =
                DarySegmentTree::<DaryInvertibleCompositeKernel>::from_keys(keys.into_iter());
            let arguments = (0..n).map(|i| (tree.get(i), M::from(i as u64)));
            let results = AffineFraction::apply_many(arguments);
            assert!(
                results.into_iter().map(|x| x.inner() as u64).eq(values
                    .iter()
                    .enumerate()
                    .map(|(i, &(a, b))| (a * i as u64 + b) % modulus))
            );
            for step in 0..1000 {
                if step == 500 {
                    // A folded value has no cached forward multiplier, even among encoded keys.
                    tree = DarySegmentTree::from_values(values.iter().enumerate().map(
                        |(i, &(a, b))| {
                            if i % B == 0 {
                                tree.fold_by_prefix_value(i..i + 1)
                            } else {
                                DaryInvertibleCompositeKernel::encode(InvertibleAffine::new(
                                    M::from(a),
                                    M::from(b),
                                ))
                            }
                        },
                    ));
                }
                if n != 0 {
                    let index = match step % 7 {
                        0 => 0,
                        1 => n - 1,
                        _ => rng.rand(n as u64) as usize,
                    };
                    let a = if step % 11 == 0 {
                        modulus - 1
                    } else {
                        rng.rand(modulus - 1) + 1
                    };
                    let b = if step % 11 == 0 { 0 } else { rng.rand(modulus) };
                    let mut keys = [InvertibleAffine::new(M::from(a), M::from(b))];
                    if step % 2 == 0 {
                        InvertibleAffine::prepare(&mut keys);
                    }
                    match step % 4 {
                        0 | 1 => {
                            tree.set(index, keys[0]);
                            values[index] = (a, b);
                        }
                        2 => {
                            tree.update(index, keys[0]);
                            let old = values[index];
                            values[index] = (old.0 * a % modulus, (old.1 * a + b) % modulus);
                        }
                        _ => {
                            tree.clear(index);
                            values[index] = (1, 0);
                        }
                    }
                    for x in [0, 1, modulus - 1] {
                        assert_eq!(
                            tree.get(index).apply(M::from(x)).inner() as u64,
                            (values[index].0 * x + values[index].1) % modulus
                        );
                    }
                }
                let (left, right) = match step % 11 {
                    0 => (0, n),
                    1 => (n, n),
                    _ => {
                        let left = rng.rand(n as u64 + 1) as usize;
                        let right = rng.rand(n as u64 + 1) as usize;
                        (left.min(right), left.max(right))
                    }
                };
                let (a, b) = values[left..right].iter().fold((1, 0), |(a, b), &(c, d)| {
                    (a * c % modulus, (b * c + d) % modulus)
                });
                let compositions = [tree.fold(left..right), tree.fold_by_prefix(left..right)];
                let arguments = compositions
                    .into_iter()
                    .flat_map(|value| [0, 1, modulus - 1].map(move |x| (value, M::from(x))));
                for ((value, x), result) in
                    arguments.clone().zip(AffineFraction::apply_many(arguments))
                {
                    let expected = (a * x.inner() as u64 + b) % modulus;
                    assert_eq!(result.inner() as u64, expected);
                    assert_eq!(value.apply(x).inner() as u64, expected);
                }
                if step % 127 == 0 {
                    let cloned = tree.clone();
                    let expected = values.iter().fold(13, |x, &(a, b)| (a * x + b) % modulus);
                    assert_eq!(
                        cloned.fold_all().apply(M::from(13u32)).inner() as u64,
                        expected
                    );
                }
            }
        }
    }

    #[test]
    fn test_redundant_residue_boundaries() {
        let p = Mod::MOD;
        let radix = 1u128 << 32;
        let boundary = [0, 1, p - 1, p, p + 1, 2 * p - 1];
        for a in boundary {
            for b in boundary {
                let sum = mod_add(a, b);
                assert!(sum < 2 * p);
                assert_eq!(sum % p, (a + b) % p);
                let difference = mod_sub(a, b);
                assert!(difference < 2 * p);
                assert_eq!(difference % p, (a + 2 * p - b) % p);
                let product = mod_mul(a, b);
                assert!(product < 2 * p);
                assert_eq!(
                    u128::from(product) * radix % u128::from(p),
                    u128::from(a) * u128::from(b) % u128::from(p),
                );
                for c in boundary {
                    for d in boundary {
                        let sum = mul_sum(a, b, c, d);
                        assert!(sum < 2 * p);
                        assert_eq!(
                            u128::from(sum) * radix % u128::from(p),
                            (u128::from(a) * u128::from(b) + u128::from(c) * u128::from(d))
                                % u128::from(p),
                        );
                    }
                }
            }
        }

        fn check<const ISA: u8>(p: u32, a: [u32; B], b: [u32; B]) {
            let node = dary_composite_leaf::leaf(a.into_iter().zip(b));
            for l in 0..=B {
                for r in l..=B {
                    let mut leaf = SumLeaf {
                        values: a,
                        weights: b,
                    };
                    let range = l..r;
                    let expected = a[range.clone()]
                        .iter()
                        .zip(&b[range.clone()])
                        .fold((ONE, 0), |acc, (&a, &b)| compose(acc, (a, b)));
                    let expected_sum = a[range.clone()].iter().map(|&a| u64::from(a)).sum::<u64>();
                    // SAFETY: the test detects ISA and all ranges are within the block.
                    let (actual, sum) = unsafe {
                        (
                            dary_composite_leaf::fold::<ISA>(&node, range.clone()),
                            leaf.fold::<ISA>(range).0,
                        )
                    };
                    assert_eq!(
                        (actual.0 % p, actual.1 % p),
                        (expected.0 % p, expected.1 % p)
                    );
                    assert!(actual.0 < 2 * p && actual.1 < 2 * p);
                    assert_eq!(u64::from(sum), expected_sum % u64::from(p));

                    let mut tags = AffineTagBlock { mul: a, add: b };
                    let neg = (p - 1, p - 1);
                    // SAFETY: the detected backend supports ISA and the range fits the block.
                    let sum = unsafe {
                        edit::<ISA, B>(Some(&mut leaf), Some(&mut tags), 1, l..r, neg, neg)
                    };
                    let mut expected = 0;
                    for i in 0..B {
                        let (x, y, z) = if (l..r).contains(&i) {
                            (a[i], b[i], a[i])
                        } else {
                            (2 * p - a[i], 2 * p - 1 - b[i], 4 * p - a[i] - b[i])
                        };
                        let values = [tags.mul[i], tags.add[i], leaf.values[i]];
                        assert!(values.iter().all(|&v| v < 2 * p));
                        assert_eq!(values.map(|v| v % p), [x % p, y % p, z % p]);
                        expected += u64::from(z);
                    }
                    assert_eq!(u64::from(sum), expected % u64::from(p));
                }
            }
        }

        let vary = std::array::from_fn(|i| boundary[i % boundary.len()]);
        check::<0>(p, [2 * p - 1; B], [2 * p - 1; B]);
        check::<0>(p, vary, vary.map(|x| 2 * p - 1 - x));
        #[cfg(target_arch = "x86_64")]
        if is_x86_feature_detected!("avx2") {
            check::<1>(p, [2 * p - 1; B], [2 * p - 1; B]);
            check::<1>(p, vary, vary.map(|x| 2 * p - 1 - x));
        }
        #[cfg(target_arch = "x86_64")]
        if is_x86_feature_detected!("avx512f") {
            check::<2>(p, [2 * p - 1; B], [2 * p - 1; B]);
            check::<2>(p, vary, vary.map(|x| 2 * p - 1 - x));
        }
    }
}
