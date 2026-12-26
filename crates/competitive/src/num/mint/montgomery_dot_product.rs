use super::{MInt, MIntDotProduct, ProductSum, montgomery::MontgomeryReduction32};

impl<M> MIntDotProduct for M
where
    M: MontgomeryReduction32,
{
    fn try_matrix_product(
        _a: &[Vec<MInt<Self>>],
        _b: &[Vec<MInt<Self>>],
    ) -> Option<Vec<Vec<MInt<Self>>>> {
        #[cfg(target_arch = "x86_64")]
        {
            MInt::try_matrix_product_simd::<true>(_a, _b)
        }
        #[cfg(not(target_arch = "x86_64"))]
        None
    }
    fn inverse_two() -> Option<MInt<Self>> {
        let modulus = Self::MOD;
        (modulus > 1 && modulus % 2 == 1).then(|| MInt::new(modulus / 2 + 1))
    }
    fn residue_view<'a>(
        input: &'a [MInt<Self>],
        output: &'a mut [MInt<Self>],
    ) -> Option<(u32, u32, &'a [u32], &'a mut [u32])> {
        Some(MInt::as_residues(input, output))
    }
    fn dot_product(x: &[MInt<Self>], y: &[MInt<Self>]) -> MInt<Self> {
        dot_product::<Self, false>(x, y)
    }
    fn dot_product_rev(x: &[MInt<Self>], y: &[MInt<Self>]) -> MInt<Self> {
        dot_product::<Self, true>(x, y)
    }
    fn product_sum() -> impl ProductSum<MInt<Self>> {
        MontgomeryProductSum(0)
    }
    fn add_scaled_assign(x: &mut [MInt<Self>], y: &[MInt<Self>], a: &MInt<Self>) {
        assert_eq!(x.len(), y.len());
        #[cfg(target_arch = "x86_64")]
        if x.len() >= 16 && Self::MOD <= 1 << 31 {
            if x.len() >= 64 && is_x86_feature_detected!("avx512f") {
                // SAFETY: AVX-512F was detected.
                unsafe { simd::add_scaled_avx512::<Self>(x, y, a) };
                return;
            }
            if is_x86_feature_detected!("avx2") {
                // SAFETY: AVX2 was detected.
                unsafe { simd::add_scaled_avx2::<Self>(x, y, a) };
                return;
            }
        }
        for (x, y) in x.iter_mut().zip(y) {
            *x += *a * *y;
        }
    }
}

fn dot_product<M, const REVERSE: bool>(x: &[MInt<M>], y: &[MInt<M>]) -> MInt<M>
where
    M: MontgomeryReduction32,
{
    assert_eq!(x.len(), y.len());
    #[cfg(target_arch = "x86_64")]
    if let Some(sum) = MInt::try_dot_product_simd::<REVERSE>(x, y) {
        return MInt::new_unchecked(M::reduce(u64::from(sum)));
    }
    let max_value = u64::from(M::MOD - 1);
    let block = (u64::MAX / (max_value * max_value).max(1)).min(usize::MAX as u64) as usize;
    let mut sum = 0u128;
    for (i, x) in x.chunks(block).enumerate() {
        let start = i * block;
        let product =
            |(&x, &y): (&MInt<M>, &MInt<M>)| u64::from(x.into_raw()) * u64::from(y.into_raw());
        let part: u64 = if REVERSE {
            x.iter()
                .zip(y[y.len() - start - x.len()..y.len() - start].iter().rev())
                .map(product)
                .sum()
        } else {
            x.iter().zip(&y[start..start + x.len()]).map(product).sum()
        };
        sum += u128::from(part);
    }
    reduce_sum(sum)
}

#[repr(transparent)]
struct MontgomeryProductSum(u64);

impl<M> ProductSum<MInt<M>> for MontgomeryProductSum
where
    M: MontgomeryReduction32,
{
    fn add_products<const N: usize>(&mut self, terms: [(&MInt<M>, &MInt<M>); N]) {
        let product =
            |(x, y): (&MInt<M>, &MInt<M>)| u64::from(x.into_raw()) * u64::from(y.into_raw());
        let modulus = u128::from(M::MOD);
        let half = 1u64 << 63;
        if N as u128 * (modulus - 1).pow(2) <= u128::from(half) - modulus {
            // Subtracting the largest multiple of m below 2^63 leaves less
            // than 2^63 + m, so the next batch fits without a carry.
            if self.0 >= half {
                self.0 -= half / u64::from(M::MOD) * u64::from(M::MOD);
            }
            self.0 += terms.into_iter().map(product).sum::<u64>();
        } else {
            let add: u128 = terms.into_iter().map(|p| u128::from(product(p))).sum();
            self.0 = ((u128::from(self.0) + add) % modulus) as u64;
        }
    }

    fn finish(self) -> MInt<M> {
        reduce_sum(u128::from(self.0))
    }

    fn modular_view<'a>(
        factors: &'a [MInt<M>],
        sums: &'a mut [Self],
    ) -> Option<(u32, &'a [u32], &'a mut [u64])> {
        // SAFETY: both wrappers are transparent. Every u64 is a valid deferred sum.
        unsafe {
            Some((
                M::MOD,
                std::slice::from_raw_parts(factors.as_ptr().cast(), factors.len()),
                std::slice::from_raw_parts_mut(sums.as_mut_ptr().cast(), sums.len()),
            ))
        }
    }
}

fn reduce_sum<M>(sum: u128) -> MInt<M>
where
    M: MontgomeryReduction32,
{
    // Montgomery reduction accepts values below modulus * 2^32.
    let value = if sum < (M::MOD as u128) << 32 {
        sum as u64
    } else if sum <= u64::MAX as u128 {
        sum as u64 % M::MOD as u64
    } else {
        (sum % M::MOD as u128) as u64
    };
    MInt::new_unchecked(M::reduce(value))
}

#[cfg(target_arch = "x86_64")]
mod simd {
    use super::super::montgomery_simd::{
        add_mod_256, add_mod_512, montgomery_mul_256_fixed, montgomery_mul_512_fixed,
    };
    use super::{MInt, MontgomeryReduction32};
    use std::arch::x86_64::*;

    macro_rules! add_scaled {
        ($feature:literal, $lanes:literal, $scaled:ident;
            $load:ident, $store:ident, $set32:ident, $min:ident, $sub32:ident, $mul_fixed:ident, $add_mod:ident
        ) => {
            #[target_feature(enable = $feature)]
            pub fn $scaled<M>(x: &mut [MInt<M>], y: &[MInt<M>], a: &MInt<M>)
            where
                M: MontgomeryReduction32,
            {
                assert_eq!(x.len(), y.len());
                let factor = $set32(a.into_raw() as i32);
                let factor_r = $set32(a.into_raw().wrapping_mul(M::R) as i32);
                let modulus = $set32(M::MOD as i32);
                let end = x.len() / $lanes * $lanes;
                for i in (0..end).step_by($lanes) {
                    // SAFETY: the complete vectors fit both equally long slices.
                    let (value, old) = unsafe {
                        (
                            $load(y.as_ptr().add(i).cast()),
                            $load(x.as_ptr().add(i).cast()),
                        )
                    };
                    let product = $mul_fixed(value, factor, factor_r, modulus);
                    let product = $min(product, $sub32(product, modulus));
                    let sum = $add_mod(old, product, modulus);
                    // SAFETY: this is the same in-bounds vector as the load above.
                    unsafe { $store(x.as_mut_ptr().add(i).cast(), sum) };
                }
                for (x, y) in x[end..].iter_mut().zip(&y[end..]) {
                    *x += *a * *y;
                }
            }
        };
    }

    add_scaled!("avx2", 8, add_scaled_avx2;
        _mm256_loadu_si256, _mm256_storeu_si256, _mm256_set1_epi32,
        _mm256_min_epu32, _mm256_sub_epi32, montgomery_mul_256_fixed, add_mod_256);
    add_scaled!("avx512f", 16, add_scaled_avx512;
        _mm512_loadu_si512, _mm512_storeu_si512, _mm512_set1_epi32,
        _mm512_min_epu32, _mm512_sub_epi32, montgomery_mul_512_fixed, add_mod_512);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        num::montgomery::{MInt998244353, Modulo167772161, Modulo998244353},
        tools::Xorshift,
    };

    #[test]
    fn test_dot_product() {
        fn check<M>()
        where
            M: MontgomeryReduction32,
        {
            let mut rng = Xorshift::default();
            let lengths: Vec<_> = (0..=129)
                .chain([
                    255, 256, 257, 511, 512, 513, 1023, 1024, 1025, 65535, 65536, 65537,
                ])
                .chain((0..32).map(|_| rng.random(130..65535)))
                .collect();
            for n in lengths {
                for maximum in [false, true] {
                    let x: Vec<_> = (0..n + 1)
                        .map(|_| {
                            if maximum {
                                M::MOD - 1
                            } else {
                                rng.random(..M::MOD)
                            }
                        })
                        .collect();
                    let y: Vec<_> = (0..n + 1)
                        .map(|_| {
                            if maximum {
                                M::MOD - 1
                            } else {
                                rng.random(..M::MOD)
                            }
                        })
                        .collect();
                    // Offset slices also exercise unaligned SIMD loads.
                    let (x, y) = (&x[1..], &y[1..]);
                    let a: Vec<_> = x.iter().map(|&x| MInt::<M>::from(x)).collect();
                    let b: Vec<_> = y.iter().map(|&y| MInt::<M>::from(y)).collect();
                    for reverse in [false, true] {
                        let expected: u128 = x
                            .iter()
                            .enumerate()
                            .map(|(i, &x)| {
                                x as u128 * y[if reverse { n - 1 - i } else { i }] as u128
                            })
                            .sum();
                        let value = if reverse {
                            M::dot_product_rev(&a, &b)
                        } else {
                            M::dot_product(&a, &b)
                        };
                        assert_eq!(value.inner() as u128, expected % M::MOD as u128);
                    }
                }
            }
        }

        enum Modulo3 {}
        impl MontgomeryReduction32 for Modulo3 {
            const MOD: u32 = 3;
        }
        enum Modulo2147483647 {}
        impl MontgomeryReduction32 for Modulo2147483647 {
            const MOD: u32 = 2_147_483_647;
        }
        check::<Modulo3>();
        check::<Modulo167772161>();
        check::<Modulo998244353>();
        check::<Modulo2147483647>();
    }

    #[test]
    fn product_sum() {
        let x = MInt998244353::new_unchecked(Modulo998244353::MOD - 1);
        let modulus = u64::from(Modulo998244353::MOD);
        for start in [0, (1 << 63) - 1, 1 << 63, u64::MAX - 1, u64::MAX] {
            let mut sum = MontgomeryProductSum(start);
            sum.add_products([(&x, &x); 2]);
            sum.add_products([(&x, &x); 9]);
            sum.add_products([(&x, &x); 32]);
            let expected = MInt998244353::new_unchecked(Modulo998244353::reduce(start % modulus))
                + MInt998244353::from(43u32) * x * x;
            assert_eq!(ProductSum::<MInt998244353>::finish(sum), expected);
        }
    }
}
