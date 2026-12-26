use super::{MInt, MIntBase, MIntDotProduct, mint_basic::*};
#[cfg(target_arch = "x86_64")]
use super::{SimdBackend, simd_backend};

#[macro_export]
macro_rules! impl_basic_mint_dot_product {
    (u32, u64; $($name:ident),* $(,)?) => {
        $($crate::impl_basic_mint_dot_product!(@impl #[inline(always)] simd32, simd32, $name, u32, u64);)*
    };
    (u64, u128; $($name:ident),* $(,)?) => {
        $($crate::impl_basic_mint_dot_product!(@impl #[inline] scalar, scalar64, $name, u64, u128);)*
    };
    ($basety:ty, $upperty:ty; $($name:ident),* $(,)?) => {
        $($crate::impl_basic_mint_dot_product!(@impl #[inline] scalar, scalar, $name, $basety, $upperty);)*
    };
    (@impl #[$inline:meta] $kind:ident, $batch:ident, $name:ident, $basety:ty, $upperty:ty) => {
        impl MIntDotProduct for $name {
            fn try_matrix_product(_a: &[Vec<MInt<Self>>], _b: &[Vec<MInt<Self>>]) -> Option<Vec<Vec<MInt<Self>>>> {
                $crate::impl_basic_mint_dot_product!(@matrix_product $kind, _a, _b)
            }
            fn inverse_two() -> Option<MInt<Self>> {
                let modulus = Self::get_mod();
                (modulus > 1 && modulus % 2 == 1).then(|| MInt::new(modulus / 2 + 1))
            }
            #[$inline]
            fn dot_product(x: &[MInt<Self>], y: &[MInt<Self>]) -> MInt<Self> {
                $crate::impl_basic_mint_dot_product!(@dot_product $kind, $name, x, y, $basety, $upperty, false)
            }
            #[$inline]
            fn dot_product_rev(x: &[MInt<Self>], y: &[MInt<Self>]) -> MInt<Self> {
                $crate::impl_basic_mint_dot_product!(@dot_product $kind, $name, x, y, $basety, $upperty, true)
            }
            $crate::impl_basic_mint_dot_product!(@batch $batch, $name);
            #[inline]
            fn add_scaled_assign(x: &mut [MInt<Self>], y: &[MInt<Self>], a: &MInt<Self>) {
                assert_eq!(x.len(), y.len());
                $crate::impl_basic_mint_dot_product!(@add_scaled $kind, $name, x, y, a);
                for (x, y) in x.iter_mut().zip(y) { *x += *a * *y; }
            }
        }
        $crate::impl_basic_mint_dot_product!(@simd_functions $kind, $name);
    };
    (@dot_product scalar, $name:ident, $x:ident, $y:ident, $basety:ty, $upperty:ty, $reverse:literal) => {{
        assert_eq!($x.len(), $y.len());
        let modulus = Self::get_mod() as $upperty;
        let max_value = modulus - 1;
        let block = ((<$upperty>::MAX - max_value) / (max_value * max_value).max(1))
            .min(usize::MAX as $upperty) as usize;
        let mut result = 0 as $upperty;
        for (i, (x, y)) in $x.chunks(block).zip($y.chunks(block)).enumerate() {
            let start = i * block;
            let sum: $upperty = if $reverse {
                x.iter()
                    .zip($y[$y.len() - start - x.len()..$y.len() - start].iter().rev())
                    .map(|(&x, &y)| x.inner() as $upperty * y.inner() as $upperty)
                    .sum()
            } else {
                x.iter()
                    .zip(y)
                    .map(|(&x, &y)| x.inner() as $upperty * y.inner() as $upperty)
                    .sum()
            };
            result += sum % modulus;
            if result >= modulus {
                result -= modulus;
            }
        }
        MInt::new_unchecked(result as $basety)
    }};
    (@dot_product simd32, $name:ident, $x:ident, $y:ident, $basety:ty, $upperty:ty, $reverse:literal) => {{
        #[cfg(target_arch = "x86_64")]
        if let Some(result) = MInt::try_dot_product_simd::<$reverse>($x, $y) {
            return MInt::new_unchecked(result);
        }
        $crate::impl_basic_mint_dot_product!(@dot_product scalar, $name, $x, $y, $basety, $upperty, $reverse)
    }};
    (@batch scalar, $name:ident) => {};
    (@batch simd32, $name:ident) => {
        fn residue_view<'a>(
            input: &'a [MInt<Self>], output: &'a mut [MInt<Self>],
        ) -> Option<(u32, u32, &'a [u32], &'a mut [u32])> {
            Some(MInt::as_residues(input, output))
        }
        fn dot_product_batch<const N: usize>(
            x: &[[MInt<Self>; N]], y: &[[MInt<Self>; N]],
        ) -> [MInt<Self>; N] {
            #[inline(always)]
            fn accumulate<const N: usize>(
                x: &[[MInt<$name>; N]], y: &[[MInt<$name>; N]], sums: &mut [u64],
                columns: impl Fn(&[MInt<$name>; N]) -> &[MInt<$name>],
                modulus: u64, block: usize,
            ) {
                let (mut x, mut y) = (x, y);
                while !x.is_empty() {
                    let length = x.len().min(block);
                    let (left, rest_x) = x.split_at(length);
                    let (right, rest_y) = y.split_at(length);
                    for (x, y) in left.iter().zip(right) {
                        for ((sum, x), y) in sums.iter_mut().zip(columns(x)).zip(columns(y)) {
                            *sum += u64::from(x.inner()) * u64::from(y.inner());
                        }
                    }
                    for sum in sums.iter_mut() {
                        *sum %= modulus;
                    }
                    (x, y) = (rest_x, rest_y);
                }
            }
            #[inline(always)]
            fn product<const N: usize, const TILED: bool>(
                x: &[[MInt<$name>; N]], y: &[[MInt<$name>; N]],
            ) -> [MInt<$name>; N] {
                let modulus = u64::from($name::get_mod());
                let maximum = modulus - 1;
                let block = ((u64::MAX - maximum) / (maximum * maximum).max(1)).min(usize::MAX as u64) as usize;
                let mut sums = [0u64; N];
                // Tiling limits the live AVX2 accumulators. With several reduction blocks,
                // a single pass over the rows keeps the input in traversal order.
                if TILED && x.len() <= block {
                    let (tiles, tail) = sums.as_chunks_mut::<32>();
                    let tail_start = tiles.len() * 32;
                    for (i, tile) in tiles.iter_mut().enumerate() {
                        accumulate(x, y, tile, |row| &row.as_chunks::<32>().0[i], modulus, block);
                    }
                    if !tail.is_empty() {
                        accumulate(x, y, tail, |row| &row[tail_start..], modulus, block);
                    }
                } else {
                    accumulate(x, y, &mut sums, |row| row, modulus, block);
                }
                sums.map(|sum| MInt::new_unchecked(sum as u32))
            }
            assert_eq!(x.len(), y.len());
            $crate::avx_helper!(@versions avx512, avx2; <const N: usize, const TILED: bool>(
                x: &[[MInt<$name>; N]], y: &[[MInt<$name>; N]],
            ) -> [MInt<$name>; N] { product::<N, TILED>(x, y) });
            // SAFETY: the dispatcher checks the features used by each kernel.
            $crate::avx_helper!(@dispatch simd_backend, SimdBackend;
                unsafe { avx512::<N, false>(x, y) }, unsafe { avx2::<N, true>(x, y) }, product::<N, false>(x, y)
            )
        }
    };
    (@batch scalar64, $name:ident) => {
        fn dot_product_batch<const N: usize>(
            x: &[[MInt<Self>; N]], y: &[[MInt<Self>; N]],
        ) -> [MInt<Self>; N] {
            assert_eq!(x.len(), y.len());
            let modulus = Self::get_mod();
            let maximum = u128::from(modulus - 1);
            let bound = (maximum * maximum).checked_mul(x.len() as u128);
            // A nonempty column whose sum bound fits in u64 has residues that fit in u32.
            if bound.is_some_and(|sum| sum <= u128::from(u64::MAX)) {
                let mut sums = [0u64; N];
                for (x, y) in x.iter().zip(y) {
                    for i in 0..N {
                        sums[i] += u64::from(x[i].inner() as u32) * u64::from(y[i].inner() as u32);
                    }
                }
                return sums.map(|sum| MInt::new_unchecked(sum % modulus));
            }
            let modulus = u128::from(modulus);
            let mut sums = [0u128; N];
            for (x, y) in x.iter().zip(y) {
                for i in 0..N {
                    let product = u128::from(x[i].inner()) * u128::from(y[i].inner());
                    let (sum, carry) = sums[i].overflowing_add(product);
                    // Subtracting modulus * 2^64 from the full sum fits because each product is smaller.
                    sums[i] = if bound.is_none() && carry {
                        sum.wrapping_sub(modulus << 64)
                    } else {
                        sum
                    };
                }
            }
            sums.map(|sum| MInt::new_unchecked((sum % modulus) as u64))
        }
    };
    (@matrix_product scalar, $a:ident, $b:ident) => { None };
    (@matrix_product simd32, $a:ident, $b:ident) => {{
        #[cfg(target_arch = "x86_64")]
        {
            MInt::try_matrix_product_simd::<false>($a, $b)
        }
        #[cfg(not(target_arch = "x86_64"))]
        None
    }};
    (@add_scaled scalar, $name:ident, $x:ident, $y:ident, $a:ident) => {};
    (@add_scaled simd32, $name:ident, $x:ident, $y:ident, $a:ident) => {
        #[cfg(target_arch = "x86_64")]
        if $x.len() >= 16 && Self::get_mod() <= 1 << 31 {
            if $x.len() >= 64 && is_x86_feature_detected!("avx512f") {
                // SAFETY: AVX-512F was detected.
                unsafe { Self::add_scaled_avx512($x, $y, $a.inner()) };
                return;
            }
            if is_x86_feature_detected!("avx2") {
                // SAFETY: AVX2 was detected.
                unsafe { Self::add_scaled_avx2($x, $y, $a.inner()) };
                return;
            }
        }
    };
    (@simd_functions scalar, $name:ident) => {};
    (@simd_functions simd32, $name:ident) => {
        #[cfg(target_arch = "x86_64")]
        impl $name {
            $crate::impl_basic_mint_dot_product!(@simd_width "avx2", 8, add_scaled_avx2;
                _mm256_loadu_si256, _mm256_storeu_si256, _mm256_set1_epi32,
                _mm256_srli_epi64, _mm256_slli_epi64, _mm256_mul_epu32, _mm256_or_si256, _mm256_mullo_epi32,
                _mm256_sub_epi32, _mm256_add_epi32, _mm256_min_epu32
            );
            $crate::impl_basic_mint_dot_product!(@simd_width "avx512f", 16, add_scaled_avx512;
                _mm512_loadu_si512, _mm512_storeu_si512, _mm512_set1_epi32,
                _mm512_srli_epi64, _mm512_slli_epi64, _mm512_mul_epu32, _mm512_or_si512, _mm512_mullo_epi32,
                _mm512_sub_epi32, _mm512_add_epi32, _mm512_min_epu32
            );
        }
    };

    (@scaled_value $value:ident, $old:ident, $factor:ident, $quotient:ident, $modulus:ident;
        $shr:ident, $shl:ident, $mul:ident, $or:ident, $mullo:ident,
        $sub32:ident, $add32:ident, $min32:ident
    ) => {{
        let lo = $shr::<32>($mul($value, $quotient));
        let hi = $shl::<32>($shr::<32>($mul($shr::<32>($value), $quotient)));
        let q = $or(lo, hi);
        let product = $sub32($mullo($value, $factor), $mullo(q, $modulus));
        let product = $min32(product, $sub32(product, $modulus));
        let sum = $add32($old, product);
        $min32(sum, $sub32(sum, $modulus))
    }};
    (@tail_mask 8, $len:expr) => {
        _mm256_cmpgt_epi32(_mm256_set1_epi32($len as i32), _mm256_setr_epi32(0, 1, 2, 3, 4, 5, 6, 7))
    };
    (@tail_mask 16, $len:expr) => { (1u16 << $len) - 1 };
    (@tail_load 8, $ptr:expr, $mask:ident) => { _mm256_maskload_epi32($ptr, $mask) };
    (@tail_load 16, $ptr:expr, $mask:ident) => { _mm512_maskz_loadu_epi32($mask, $ptr) };
    (@tail_store 8, $ptr:expr, $mask:ident, $value:ident) => { _mm256_maskstore_epi32($ptr, $mask, $value) };
    (@tail_store 16, $ptr:expr, $mask:ident, $value:ident) => { _mm512_mask_storeu_epi32($ptr, $mask, $value) };
    (@simd_width $feature:literal, $lanes:tt, $scaled:ident;
        $load:ident, $store:ident, $set32:ident, $shr:ident, $shl:ident,
        $mul:ident, $or:ident, $mullo:ident, $sub32:ident, $add32:ident, $min32:ident
    ) => {
        #[target_feature(enable = $feature)]
        fn $scaled(x: &mut [MInt<Self>], y: &[MInt<Self>], a: u32) {
            use std::arch::x86_64::*;
            assert_eq!(x.len(), y.len());
            let p = Self::get_mod();
            // The quotient underestimates floor(a*y/m) by at most one.
            let q = ((u64::from(a) << 32) / u64::from(p)) as u32;
            let modulus = $set32(p as i32);
            let factor = $set32(a as i32);
            let quotient = $set32(q as i32);
            let end = x.len() / $lanes * $lanes;
            for i in (0..end).step_by($lanes) {
                // SAFETY: the complete vectors fit both equally long slices.
                unsafe {
                    let value = $load(y.as_ptr().add(i).cast());
                    let old = $load(x.as_ptr().add(i).cast());
                    let sum = $crate::impl_basic_mint_dot_product!(@scaled_value value, old, factor, quotient, modulus;
                        $shr, $shl, $mul, $or, $mullo, $sub32, $add32, $min32);
                    $store(x.as_mut_ptr().add(i).cast(), sum);
                }
            }
            if end < x.len() {
                let mask = $crate::impl_basic_mint_dot_product!(@tail_mask $lanes, x.len() - end);
                // SAFETY: the mask selects the remaining elements of both slices.
                unsafe {
                    let value = $crate::impl_basic_mint_dot_product!(@tail_load $lanes, y.as_ptr().add(end).cast(), mask);
                    let old = $crate::impl_basic_mint_dot_product!(@tail_load $lanes, x.as_ptr().add(end).cast(), mask);
                    let sum = $crate::impl_basic_mint_dot_product!(@scaled_value value, old, factor, quotient, modulus;
                        $shr, $shl, $mul, $or, $mullo, $sub32, $add32, $min32);
                    $crate::impl_basic_mint_dot_product!(@tail_store $lanes, x.as_mut_ptr().add(end).cast(), mask, sum);
                }
            }
        }
    };
}

impl_basic_mint_dot_product!(u32, u64; Modulo998244353, Modulo1000000007, Modulo1000000009, DynModuloU32);
impl_basic_mint_dot_product!(u64, u128; DynModuloU64);
impl MIntDotProduct for Modulo2 {
    fn inverse_two() -> Option<MInt<Self>> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::Xorshift;

    #[test]
    fn test_dot_product_u32() {
        let mut rng = Xorshift::default();
        let lengths: Vec<_> = (0..=65)
            .chain([
                95, 96, 97, 127, 128, 129, 255, 256, 257, 511, 512, 513, 4095, 4096, 4097,
            ])
            .chain((0..16).map(|_| rng.random(66..4095)))
            .collect();
        for modulus in [
            1,
            2,
            17,
            998_244_353,
            (1 << 30) - 1,
            1 << 30,
            (1 << 30) + 1,
            (1 << 31) - 1,
            1 << 31,
            (1 << 31) + 1,
            u32::MAX,
        ] {
            DynMIntU32::set_mod(modulus);
            for &n in &lengths {
                for maximum in [false, true] {
                    let x: Vec<_> = (0..=n)
                        .map(|_| {
                            DynMIntU32::new_unchecked(if maximum {
                                modulus - 1
                            } else {
                                rng.random(..modulus)
                            })
                        })
                        .collect();
                    let y: Vec<_> = (0..=n)
                        .map(|_| {
                            DynMIntU32::new_unchecked(if maximum {
                                modulus - 1
                            } else {
                                rng.random(..modulus)
                            })
                        })
                        .collect();
                    let (x, y) = (&x[1..], &y[1..]);
                    for reverse in [false, true] {
                        let expected: u128 = x
                            .iter()
                            .enumerate()
                            .map(|(i, x)| {
                                x.inner() as u128
                                    * y[if reverse { n - 1 - i } else { i }].inner() as u128
                            })
                            .sum();
                        let expected = (expected % modulus as u128) as u32;
                        let actual = if reverse {
                            DynModuloU32::dot_product_rev(x, y)
                        } else {
                            DynModuloU32::dot_product(x, y)
                        };
                        assert_eq!(actual.inner(), expected);
                    }
                }
            }
        }
        DynMIntU32::set_mod(1_000_000_007);
    }

    #[test]
    fn test_dot_product_u64() {
        let mut rng = Xorshift::default();
        let lengths: Vec<_> = (0..=65)
            .chain([127, 128, 129, 255, 256, 257, 4095, 4096, 4097])
            .chain((0..16).map(|_| rng.random(66..4095)))
            .collect();
        for modulus in [
            1,
            2,
            17,
            998_244_353,
            u32::MAX as u64 + 1,
            (1 << 63) - 1,
            1 << 63,
            u64::MAX,
        ] {
            DynMIntU64::set_mod(modulus);
            for &n in &lengths {
                for maximum in [false, true] {
                    let x: Vec<_> = (0..=n)
                        .map(|_| {
                            DynMIntU64::new_unchecked(if maximum {
                                modulus - 1
                            } else {
                                rng.random(..modulus)
                            })
                        })
                        .collect();
                    let y: Vec<_> = (0..=n)
                        .map(|_| {
                            DynMIntU64::new_unchecked(if maximum {
                                modulus - 1
                            } else {
                                rng.random(..modulus)
                            })
                        })
                        .collect();
                    let (x, y) = (&x[1..], &y[1..]);
                    for reverse in [false, true] {
                        let modulus = modulus as u128;
                        let expected = x.iter().enumerate().fold(0u128, |sum, (i, x)| {
                            let product = x.inner() as u128
                                * y[if reverse { n - 1 - i } else { i }].inner() as u128;
                            (sum + product % modulus) % modulus
                        });
                        let actual = if reverse {
                            DynModuloU64::dot_product_rev(x, y)
                        } else {
                            DynModuloU64::dot_product(x, y)
                        };
                        assert_eq!(actual.inner() as u128, expected);
                    }
                }
            }
        }
        DynMIntU64::set_mod(1_000_000_007);
    }

    #[test]
    fn batched_inner_products() {
        use crate::num::MIntConvert;

        fn check<M, const WIDTH: usize>(rng: &mut Xorshift)
        where
            M: MIntDotProduct + MIntConvert<u64>,
        {
            let modulus = M::mod_into();
            let mut make_row = || -> [MInt<M>; WIDTH] {
                std::array::from_fn(|i| {
                    MInt::from(match i % 3 {
                        0 => modulus - 1,
                        1 => 0,
                        _ => rng.random(..modulus),
                    })
                })
            };
            let x: Vec<_> = (0..65).map(|_| make_row()).collect();
            let y: Vec<_> = (0..65).map(|_| make_row()).collect();
            for n in 0..=65 {
                let actual = M::dot_product_batch(&x[..n], &y[..n]);
                for (i, value) in actual.into_iter().enumerate() {
                    let modulus = u128::from(modulus);
                    let sum = x[..n].iter().zip(&y).fold(0u128, |sum, (x, y)| {
                        let product = u128::from(u64::from(x[i])) * u128::from(u64::from(y[i]));
                        (sum + product) % modulus
                    });
                    assert_eq!(u128::from(u64::from(value)), sum);
                }
            }
        }

        let mut rng = Xorshift::default();
        for modulus in [1, 2, 17, 998_244_353, 1 << 31, u32::MAX] {
            DynModuloU32::set_mod(modulus);
            check::<DynModuloU32, 17>(&mut rng);
            check::<DynModuloU32, 65>(&mut rng);
        }
        for modulus in [1, 2, 998_244_353, 1 << 32, 1 << 48, 1 << 63, u64::MAX] {
            DynModuloU64::set_mod(modulus);
            check::<DynModuloU64, 17>(&mut rng);
        }
        DynModuloU32::set_mod(1_000_000_007);
        DynModuloU64::set_mod(1_000_000_007);
    }
}
