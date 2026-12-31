use super::{DotProduct, MInt, MIntBase, MIntConvert, ProductSum};

pub trait MIntDotProduct: MIntBase + Sized {
    /// Returns the inverse of two for odd moduli greater than one.
    fn inverse_two() -> Option<MInt<Self>>;

    /// Returns the modulus, the representation of one, and both slices as reduced residues.
    /// One is represented by 1 or by 2^32 modulo the modulus.
    fn residue_view<'a>(
        _input: &'a [MInt<Self>],
        _output: &'a mut [MInt<Self>],
    ) -> Option<(u32, u32, &'a [u32], &'a mut [u32])> {
        None
    }

    fn dot_product(x: &[MInt<Self>], y: &[MInt<Self>]) -> MInt<Self> {
        assert_eq!(x.len(), y.len());
        x.iter()
            .zip(y)
            .fold(MInt::new_unchecked(Self::mod_zero()), |sum, (&x, &y)| {
                sum + x * y
            })
    }

    /// Computes the inner product of `x` and the reversed `y`.
    fn dot_product_rev(x: &[MInt<Self>], y: &[MInt<Self>]) -> MInt<Self> {
        assert_eq!(x.len(), y.len());
        x.iter()
            .zip(y.iter().rev())
            .fold(MInt::new_unchecked(Self::mod_zero()), |sum, (&x, &y)| {
                sum + x * y
            })
    }

    /// Computes one inner product per column.
    fn dot_product_batch<const N: usize>(
        x: &[[MInt<Self>; N]],
        y: &[[MInt<Self>; N]],
    ) -> [MInt<Self>; N] {
        assert_eq!(x.len(), y.len());
        let mut sums = std::array::from_fn(|_| MInt::new_unchecked(Self::mod_zero()));
        for (x, y) in x.iter().zip(y) {
            for i in 0..N {
                sums[i] += x[i] * y[i];
            }
        }
        sums
    }

    fn product_sum() -> impl ProductSum<MInt<Self>> {
        MInt::new_unchecked(Self::mod_zero())
    }

    fn add_scaled_assign(x: &mut [MInt<Self>], y: &[MInt<Self>], a: &MInt<Self>) {
        assert_eq!(x.len(), y.len());
        for (x, y) in x.iter_mut().zip(y) {
            *x += *a * *y;
        }
    }
}

impl<M> DotProduct for MInt<M>
where
    M: MIntDotProduct,
{
    #[inline]
    fn inverse_two() -> Option<Self> {
        M::inverse_two()
    }

    #[inline]
    fn residue_view<'a>(
        input: &'a [Self],
        output: &'a mut [Self],
    ) -> Option<(u32, u32, &'a [u32], &'a mut [u32])> {
        M::residue_view(input, output)
    }

    #[inline]
    fn dot_product(x: &[Self], y: &[Self]) -> Self {
        assert_eq!(x.len(), y.len());
        M::dot_product(x, y)
    }

    #[inline]
    fn dot_product_batch<const N: usize>(x: &[[Self; N]], y: &[[Self; N]]) -> [Self; N] {
        M::dot_product_batch(x, y)
    }

    #[inline]
    fn product_sum() -> impl ProductSum<Self> {
        M::product_sum()
    }

    #[inline]
    fn add_scaled_assign(x: &mut [Self], y: &[Self], a: &Self) {
        M::add_scaled_assign(x, y, a);
    }
}

impl<M> ProductSum<MInt<M>> for u64
where
    M: MIntConvert<u64, Inner = u32>,
{
    #[inline]
    fn add_products<const N: usize>(&mut self, terms: [(&MInt<M>, &MInt<M>); N]) {
        let product =
            |(x, y): (&MInt<M>, &MInt<M>)| u64::from(x.into_raw()) * u64::from(y.into_raw());
        let modulus = u128::from(M::get_mod());
        let half = 1u64 << 63;
        if N as u128 * (modulus - 1).pow(2) <= u128::from(half) - modulus {
            // Subtracting the largest multiple of m below 2^63 leaves less
            // than 2^63 + m, so the next batch fits without a carry.
            if *self >= half {
                *self -= half / u64::from(M::get_mod()) * u64::from(M::get_mod());
            }
            *self += terms.into_iter().map(product).sum::<u64>();
        } else {
            let add: u128 = terms.into_iter().map(|p| u128::from(product(p))).sum();
            *self = ((u128::from(*self) + add) % modulus) as u64;
        }
    }

    #[inline]
    fn finish(self) -> MInt<M> {
        self.finish_modular(M::get_mod(), usize::MAX)
    }

    #[inline]
    fn finish_modular(self, _modulus: u32, _terms: usize) -> MInt<M> {
        let reduced = MInt::<M>::from(self).inner();
        MInt::new_unchecked(M::mod_inner(reduced))
    }

    fn modular_view<'a>(
        factors: &'a [MInt<M>],
        sums: &'a mut [Self],
    ) -> Option<(u32, &'a [u32], &'a mut [u64], usize)> {
        let (p, _, raw, _) = MInt::as_residues(factors, &mut []);
        let max = u64::from(p - 1);
        // Reserve p - 1 for the reduced sum carried over from the previous block.
        let block = ((u64::MAX - max) / (max * max).max(1)).min(usize::MAX as u64) as usize;
        Some((p, raw, sums, block))
    }
}

impl<M> MInt<M>
where
    M: MIntBase<Inner = u32>,
{
    /// Returns the modulus, the representation of one, and both slices as reduced residues.
    /// Values written to the output must stay below the modulus.
    pub fn as_residues<'a>(
        input: &'a [Self],
        output: &'a mut [Self],
    ) -> (u32, u32, &'a [u32], &'a mut [u32]) {
        // SAFETY: MInt is transparent over u32, and every u32 is a valid bit pattern.
        let (input, output) = unsafe {
            (
                std::slice::from_raw_parts(input.as_ptr().cast(), input.len()),
                std::slice::from_raw_parts_mut(output.as_mut_ptr().cast(), output.len()),
            )
        };
        (M::get_mod(), M::mod_one(), input, output)
    }
}

#[cfg(target_arch = "x86_64")]
mod simd {
    use super::{MInt, MIntBase};

    macro_rules! reverse {
        (8, $value:ident) => {
            _mm256_permutevar8x32_epi32($value, _mm256_setr_epi32(7, 6, 5, 4, 3, 2, 1, 0))
        };
        (16, $value:ident) => {
            _mm512_permutexvar_epi32(
                _mm512_setr_epi32(15, 14, 13, 12, 11, 10, 9, 8, 7, 6, 5, 4, 3, 2, 1, 0),
                $value,
            )
        };
    }

    macro_rules! dot_product {
        ($feature:literal, $vector:ident, $lanes:tt, $dot:ident;
            $load:ident, $set64:ident, $zero:ident, $shr:ident,
            $mul:ident, $min32:ident, $sub32:ident, $add64:ident
        ) => {
            #[target_feature(enable = $feature)]
            fn $dot<const REVERSE: bool>(x: &[Self], y: &[Self]) -> u32 {
                use std::arch::x86_64::*;
                assert_eq!(x.len(), y.len());
                let modulus = Self::get_mod() as u64;
                let (products, bound) = if modulus <= 1 << 30 {
                    (8, 2 * modulus)
                } else if modulus <= 1 << 31 {
                    (2, modulus)
                } else {
                    (
                        ((u64::MAX - (modulus - 1)) / ((modulus - 1) * (modulus - 1))) as usize,
                        0,
                    )
                };
                // For moduli up to 2^31, each batch adds less than bound*2^32.
                let bound = $set64((bound << 32) as i64);
                let len = x.len();
                let end = len / $lanes * $lanes;
                let mut even = $zero();
                let mut odd = even;
                let mut offset = 0;
                let mut result = 0u64;
                loop {
                    while offset + $lanes <= len {
                        let batch_end = (offset + $lanes * products).min(end);
                        while offset < batch_end {
                            let j = if REVERSE {
                                len - offset - $lanes
                            } else {
                                offset
                            };
                            // SAFETY: the complete vectors fit at their respective offsets.
                            let (xv, mut yv) = unsafe {
                                (
                                    $load(x.as_ptr().add(offset).cast()),
                                    $load(y.as_ptr().add(j).cast()),
                                )
                            };
                            if REVERSE {
                                yv = reverse!($lanes, yv);
                            }
                            even = $add64(even, $mul(xv, yv));
                            odd = $add64(odd, $mul($shr::<32>(xv), $shr::<32>(yv)));
                            offset += $lanes;
                        }
                        if modulus > 1 << 31 {
                            break;
                        }
                        even = $min32(even, $sub32(even, bound));
                        odd = $min32(odd, $sub32(odd, bound));
                    }
                    // SAFETY: the vectors and the array occupy the same number of bytes.
                    let lanes =
                        unsafe { std::mem::transmute::<[$vector; 2], [u64; $lanes]>([even, odd]) };
                    let mut low = 0u64;
                    let mut high = 0u64;
                    for lane in lanes {
                        low += lane as u32 as u64;
                        high += lane >> 32;
                    }
                    result = (result + low + (high % modulus) * ((1u64 << 32) % modulus)) % modulus;
                    if offset + $lanes > len {
                        break;
                    }
                    even = $zero();
                    odd = even;
                }
                let x = &x[offset..];
                let y = if REVERSE { &y[..x.len()] } else { &y[offset..] };
                // At most 15 terms remain, and 15*(p-1)^2 + (p-1) fits for p <= 2^30.
                let products = if modulus <= 1 << 30 { $lanes } else { products };
                for (i, x) in x.chunks(products).enumerate() {
                    let start = i * products;
                    let product = |(&x, &y): (&Self, &Self)| {
                        u64::from(x.into_raw()) * u64::from(y.into_raw())
                    };
                    let sum: u64 = if REVERSE {
                        x.iter()
                            .zip(y[y.len() - start - x.len()..y.len() - start].iter().rev())
                            .map(product)
                            .sum()
                    } else {
                        x.iter().zip(&y[start..]).map(product).sum()
                    };
                    result = (result + sum) % modulus;
                }
                result as u32
            }
        };
    }

    impl<M> MInt<M>
    where
        M: MIntBase<Inner = u32>,
    {
        /// Returns the inner product of the stored residues modulo the modulus when SIMD is used.
        /// If `REVERSE` is set, pairs the left slice with the right slice in reverse order.
        #[inline]
        pub fn try_dot_product_simd<const REVERSE: bool>(x: &[Self], y: &[Self]) -> Option<u32> {
            if x.len() >= 32 {
                if is_x86_feature_detected!("avx512f") {
                    // SAFETY: AVX-512F was detected.
                    return Some(unsafe { Self::dot_product_avx512::<REVERSE>(x, y) });
                }
                if is_x86_feature_detected!("avx2") {
                    // SAFETY: AVX2 was detected.
                    return Some(unsafe { Self::dot_product_avx2::<REVERSE>(x, y) });
                }
            }
            None
        }

        dot_product!("avx2", __m256i, 8, dot_product_avx2;
            _mm256_loadu_si256, _mm256_set1_epi64x, _mm256_setzero_si256,
            _mm256_srli_epi64, _mm256_mul_epu32, _mm256_min_epu32, _mm256_sub_epi32, _mm256_add_epi64);
        dot_product!("avx512f", __m512i, 16, dot_product_avx512;
            _mm512_loadu_si512, _mm512_set1_epi64, _mm512_setzero_si512,
            _mm512_srli_epi64, _mm512_mul_epu32, _mm512_min_epu32, _mm512_sub_epi32, _mm512_add_epi64);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        algebra::AddMulOperation,
        math::Matrix,
        num::{MIntConvert, mint_basic, montgomery},
    };

    #[test]
    fn inverse_two() {
        fn check<M>()
        where
            M: MIntDotProduct + MIntConvert<u64>,
        {
            let modulus = M::mod_into();
            let inverse = MInt::<M>::inverse_two().map(u64::from);
            if modulus > 1 && modulus % 2 == 1 {
                let value = inverse.unwrap();
                assert!(value < modulus);
                assert_eq!(2 * u128::from(value) % u128::from(modulus), 1);
            } else {
                assert_eq!(inverse, None);
            }
        }

        check::<mint_basic::Modulo2>();
        check::<mint_basic::Modulo998244353>();
        check::<mint_basic::Modulo1000000007>();
        check::<mint_basic::Modulo1000000009>();
        for modulus in [1, 2, 3, 9, u32::MAX - 1, u32::MAX] {
            mint_basic::DynModuloU32::set_mod(modulus);
            check::<mint_basic::DynModuloU32>();
        }
        for modulus in [1, 2, 3, 9, u64::MAX - 1, u64::MAX] {
            mint_basic::DynModuloU64::set_mod(modulus);
            check::<mint_basic::DynModuloU64>();
        }
        mint_basic::DynModuloU32::set_mod(1_000_000_007);
        mint_basic::DynModuloU64::set_mod(1_000_000_007);

        enum Modulo<const P: u32> {}
        impl<const P: u32> montgomery::MontgomeryReduction32 for Modulo<P> {
            const MOD: u32 = P;
        }
        check::<Modulo<1>>();
        check::<Modulo<2>>();
        check::<Modulo<9>>();
        check::<montgomery::Modulo998244353>();
        check::<Modulo<2_147_483_647>>();
    }

    #[test]
    fn scaled_assign_boundaries() {
        fn check<M>()
        where
            M: MIntDotProduct<Inner = u32>,
        {
            let p = M::get_mod();
            // At p = 2^31 - 1, 9 * 1193046471 has low word p, so its Montgomery correction is maximal.
            let residues = [0, 1, p - 2, p - 1, 1_193_046_471];
            let raw = |i: usize| MInt::<M>::new_unchecked(residues[i % residues.len()]);
            for factor in [9, p - 1].map(MInt::<M>::new_unchecked) {
                for len in [0, 1, 15, 16, 17, 31, 32, 33, 63, 64, 65, 79, 80, 81] {
                    let mut x: Vec<_> = (0..=len).map(|i| raw(i / residues.len())).collect();
                    let y: Vec<_> = (0..=len).map(raw).collect();
                    let expected: Vec<_> = x[1..]
                        .iter()
                        .zip(&y[1..])
                        .map(|(&x, &y)| {
                            let update = u64::from(factor.inner()) * u64::from(y.inner());
                            ((update + u64::from(x.inner())) % u64::from(p)) as u32
                        })
                        .collect();
                    M::add_scaled_assign(&mut x[1..], &y[1..], &factor);
                    assert!(x[1..].iter().map(|x| x.inner()).eq(expected));
                }
            }
        }
        enum ModuloBoundary {}
        impl montgomery::MontgomeryReduction32 for ModuloBoundary {
            const MOD: u32 = (1 << 31) - 1;
        }
        for modulus in [(1 << 31) - 1, 1 << 31, (1 << 31) + 1, u32::MAX] {
            mint_basic::DynMIntU32::set_mod(modulus);
            check::<mint_basic::DynModuloU32>();
        }
        check::<ModuloBoundary>();
        mint_basic::DynMIntU32::set_mod(1_000_000_007);
    }

    #[test]
    fn matrix_product_reduction_boundaries() {
        fn check<M>()
        where
            M: MIntDotProduct<Inner = u32>,
        {
            let p = M::get_mod();
            let mint = MInt::<M>::new_unchecked;
            for (n, m, k) in [(31, 65, 33), (32, 32, 33), (64, 64, 64), (65, 97, 129)] {
                let a = Matrix::<AddMulOperation<_>>::new_with((n, m), |i, j| {
                    mint(match i % 3 {
                        0 => p - 1,
                        1 => u32::from(j < 2),
                        _ => 0,
                    })
                });
                let b = Matrix::new_with((m, k), |i, j| {
                    mint(if i == 1 && j % 2 == 1 { 1 } else { p - 1 })
                });
                let actual = &a * &b;
                for i in 0..n.min(3) {
                    for j in 0..k {
                        let expected: u128 = (0..m)
                            .map(|t| u128::from(a[i][t].inner()) * u128::from(b[t][j].inner()))
                            .sum();
                        assert_eq!(u128::from(actual[i][j].inner()), expected % u128::from(p));
                    }
                }
                for i in 3..n {
                    assert_eq!(actual[i], actual[i % 3]);
                }
            }
        }
        enum ModuloBoundary {}
        impl montgomery::MontgomeryReduction32 for ModuloBoundary {
            const MOD: u32 = (1 << 30) - 1;
        }
        mint_basic::DynMIntU32::set_mod((1 << 30) - 1);
        check::<mint_basic::DynModuloU32>();
        check::<ModuloBoundary>();
        mint_basic::DynMIntU32::set_mod(1_000_000_007);
    }

    #[test]
    fn product_sum() {
        type M = mint_basic::DynMIntU32;
        for p in [1, 2, 1_000_000_007, (1 << 31) + 1, u32::MAX] {
            M::set_mod(p);
            let x = M::new_unchecked(p - 1);
            for start in [0, (1 << 63) - 1, 1 << 63, u64::MAX] {
                let mut sum = M::product_sum();
                ProductSum::modular_view(&[], std::slice::from_mut(&mut sum))
                    .unwrap()
                    .2[0] = start;
                sum.add_products([(&x, &x); 2]);
                sum.add_products([(&x, &x); 32]);
                let expected = (u128::from(start) + 34 * u128::from(p - 1).pow(2)) % u128::from(p);
                assert_eq!(sum.finish().inner(), expected as u32);
            }
        }
        M::set_mod(1_000_000_007);
    }
}
