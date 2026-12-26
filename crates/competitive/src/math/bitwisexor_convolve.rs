#[cfg(target_arch = "x86_64")]
use super::bitwise_simd;
use super::{ConvolveSteps, Field, Group, Invertible};
use std::{fmt::Debug, marker::PhantomData};

trait FromLength<const EXACT_DIVISION: bool> {
    fn from_length(len: usize) -> Self;
}

impl<T> FromLength<false> for T
where
    T: From<usize>,
{
    fn from_length(len: usize) -> Self {
        T::from(len)
    }
}

impl<T> FromLength<true> for T
where
    T: TryFrom<usize>,
    T::Error: Debug,
{
    fn from_length(len: usize) -> Self {
        T::try_from(len).unwrap()
    }
}

/// `EXACT_DIVISION` normalizes with division instead of a multiplicative inverse.
pub struct BitwisexorConvolve<M, const EXACT_DIVISION: bool = false> {
    _marker: PhantomData<fn() -> M>,
}

impl<G, const EXACT_DIVISION: bool> BitwisexorConvolve<G, EXACT_DIVISION>
where
    G: Group,
{
    #[inline]
    pub fn hadamard_transform(f: &mut [G::T]) {
        Self::hadamard_transform_rows(f, 1);
    }

    /// Transforms each column of a row-major matrix with a power-of-two row count.
    #[inline(always)]
    pub fn hadamard_transform_rows(f: &mut [G::T], width: usize) {
        let rows = f.len() / width;
        assert!(rows.is_power_of_two() && f.len().is_multiple_of(width));
        let k = rows.trailing_zeros() as usize;
        if k & 1 != 0 {
            for chunk in f.chunks_exact_mut(2 * width) {
                let (a, b) = chunk.split_at_mut(width);
                for (x, y) in a.iter_mut().zip(b) {
                    let t = G::operate(x, y);
                    *y = G::rinv_operate(x, y);
                    *x = t;
                }
            }
        }
        for i in (k & 1..k).step_by(2) {
            let stride = width << i;
            for chunk in f.chunks_exact_mut(4 * stride) {
                let (left, right) = chunk.split_at_mut(2 * stride);
                let (a, b) = left.split_at_mut(stride);
                let (c, d) = right.split_at_mut(stride);
                for (((a, b), c), d) in a.iter_mut().zip(b).zip(c).zip(d) {
                    let x = G::operate(a, b);
                    let y = G::rinv_operate(a, b);
                    let z = G::operate(c, d);
                    let w = G::rinv_operate(c, d);
                    *a = G::operate(&x, &z);
                    *b = G::operate(&y, &w);
                    *c = G::rinv_operate(&x, &z);
                    *d = G::rinv_operate(&y, &w);
                }
            }
        }
    }
}

impl<R, const EXACT_DIVISION: bool> ConvolveSteps for BitwisexorConvolve<R, EXACT_DIVISION>
where
    R: Field<
            T: PartialEq + FromLength<EXACT_DIVISION>,
            Additive: Invertible,
            Multiplicative: Invertible,
        >,
{
    type T = Vec<R::T>;
    type F = Vec<R::T>;

    fn length(t: &Self::T) -> usize {
        t.len()
    }

    fn transform(mut t: Self::T, _len: usize) -> Self::F {
        BitwisexorConvolve::<R::Additive, EXACT_DIVISION>::hadamard_transform(&mut t);
        t
    }

    fn inverse_transform(mut f: Self::F, len: usize) -> Self::T {
        BitwisexorConvolve::<R::Additive, EXACT_DIVISION>::hadamard_transform(&mut f);
        let len = R::T::from_length(len);
        if EXACT_DIVISION {
            for f in &mut f {
                *f = R::div(f, &len);
            }
        } else if !f.is_empty() {
            let inv_len = R::inv(&len);
            for f in &mut f {
                *f = R::mul(f, &inv_len);
            }
        }
        f
    }

    fn multiply(f: &mut Self::F, g: &Self::F) {
        for (f, g) in f.iter_mut().zip(g) {
            *f = R::mul(f, g);
        }
    }

    fn convolve(mut a: Self::T, mut b: Self::T) -> Self::T {
        assert_eq!(a.len(), b.len());
        #[cfg(target_arch = "x86_64")]
        if bitwise_simd::convolve::<R, { bitwise_simd::XOR }>(&mut a, &mut b).is_some() {
            return a;
        }
        let len = a.len();
        let same = a == b;
        a = Self::transform(a, len);
        if same {
            for a in a.iter_mut() {
                *a = R::mul(a, a);
            }
        } else {
            b = Self::transform(b, len);
            Self::multiply(&mut a, &b);
        }
        Self::inverse_transform(a, len)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        algebra::AddMulOperation,
        math::{BitwiseandConvolve, BitwiseorConvolve},
        num::{MInt, MIntConvert, MIntDotProduct, Zero, mint_basic::DynModuloU32, montgomery},
        rand,
        tools::{Xorshift, testutil::sample_residue},
    };

    const A: i64 = 100_000;

    #[test]
    fn test_bitwisexor_convolve() {
        let mut rng = Xorshift::default();

        for k in 0..12 {
            let n = 1 << k;
            rand!(rng, f: [-A..A; n], g: [-A..A; n]);
            let mut h = vec![0i64; n];
            for i in 0..n {
                for j in 0..n {
                    h[i ^ j] += f[i] * g[j];
                }
            }
            let i = BitwisexorConvolve::<AddMulOperation<i64>, true>::convolve(f, g);
            assert_eq!(h, i);
        }
    }

    #[test]
    fn modular_bitwise_products() {
        fn check<M>(rng: &mut Xorshift)
        where
            M: MIntDotProduct<Inner = u32> + MIntConvert<u32> + MIntConvert<usize>,
        {
            for bits in 0..=13 {
                let n = 1 << bits;
                for maximum in [false, true] {
                    let a: Vec<_> = (0..n).map(|_| sample_residue::<M>(rng, maximum)).collect();
                    let mut b: Vec<_> = (0..n).map(|_| sample_residue(rng, maximum)).collect();
                    if bits > 9 && !maximum {
                        b.fill(MInt::zero());
                        for _ in 0..16 {
                            b[rng.random(..n)] = sample_residue(rng, maximum);
                        }
                    }
                    let mut and = vec![MInt::zero(); n];
                    let mut or = and.clone();
                    let mut xor = and.clone();
                    if maximum {
                        for i in 0..n {
                            or[i] = MInt::from(3usize.pow(i.count_ones()));
                            and[i] = MInt::from(3usize.pow((n - 1 - i).count_ones()));
                            xor[i] = MInt::from(n);
                        }
                    } else {
                        for (j, &y) in b.iter().enumerate().filter(|&(_, y)| *y != MInt::zero()) {
                            for (i, &x) in a.iter().enumerate() {
                                let z = x * y;
                                and[i & j] += z;
                                or[i | j] += z;
                                xor[i ^ j] += z;
                            }
                        }
                    }
                    assert_eq!(
                        BitwiseandConvolve::<AddMulOperation<_>>::convolve(a.clone(), b.clone()),
                        and
                    );
                    assert_eq!(
                        BitwiseorConvolve::<AddMulOperation<_>>::convolve(a.clone(), b.clone()),
                        or
                    );
                    if M::get_mod() % 2 == 1 {
                        assert_eq!(
                            BitwisexorConvolve::<AddMulOperation<_>>::convolve(a, b),
                            xor
                        );
                    }
                }
            }
        }
        let mut rng = Xorshift::default();
        for p in [8, 9, (1 << 30) - 1] {
            DynModuloU32::set_mod(p);
            check::<DynModuloU32>(&mut rng);
        }
        DynModuloU32::set_mod(1_000_000_007);
        check::<montgomery::Modulo998244353>(&mut rng);
    }
}
