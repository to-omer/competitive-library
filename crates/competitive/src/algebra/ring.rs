use super::*;
use std::{
    marker::PhantomData,
    num::Wrapping,
    ops::{Add, Mul},
};

pub trait SemiRing {
    type T: Clone;
    type Additive: AbelianMonoid<T = Self::T>;
    type Multiplicative: Monoid<T = Self::T>;
    /// Optional row-update and SIMD widths for Matrix multiplication.
    /// None preserves dot_product. The row-update width is capped at the inner
    /// dimension m, and at 32 if m <= 128. ArrayMatrix uses its own fixed-size product.
    const MIN_ROW_WIDTH: Option<(usize, usize)> = None;
    /// additive identity: $0$
    fn zero() -> Self::T {
        <Self::Additive as Unital>::unit()
    }
    fn is_zero(x: &Self::T) -> bool
    where
        Self::T: PartialEq,
    {
        *x == Self::zero()
    }
    /// multiplicative identity: $1$
    fn one() -> Self::T {
        <Self::Multiplicative as Unital>::unit()
    }
    fn is_one(x: &Self::T) -> bool
    where
        Self::T: PartialEq,
    {
        *x == Self::one()
    }
    /// additive operaion: $+$
    fn add(x: &Self::T, y: &Self::T) -> Self::T {
        <Self::Additive as Magma>::operate(x, y)
    }
    /// multiplicative operaion: $+$
    fn mul(x: &Self::T, y: &Self::T) -> Self::T {
        <Self::Multiplicative as Magma>::operate(x, y)
    }

    /// Returns the multiplicative inverse of two when available.
    fn inverse_two() -> Option<Self::T> {
        None
    }

    /// Returns the modulus, the representation of one, and both slices as reduced residues.
    /// One is represented by 1 or by 2^32 modulo the modulus. Values written to the output
    /// must stay below the modulus.
    fn residue_view<'a>(
        _input: &'a [Self::T],
        _output: &'a mut [Self::T],
    ) -> Option<(u32, u32, &'a [u32], &'a mut [u32])> {
        None
    }

    fn dot_product(x: &[Self::T], y: &[Self::T]) -> Self::T {
        assert_eq!(x.len(), y.len());
        x.iter().zip(y).fold(Self::zero(), |mut sum, (x, y)| {
            Self::add_assign(&mut sum, &Self::mul(x, y));
            sum
        })
    }

    /// Computes one inner product per column.
    fn dot_product_batch<const N: usize>(x: &[[Self::T; N]], y: &[[Self::T; N]]) -> [Self::T; N] {
        assert_eq!(x.len(), y.len());
        let mut sums = std::array::from_fn(|_| Self::zero());
        for (x, y) in x.iter().zip(y) {
            for i in 0..N {
                Self::add_assign(&mut sums[i], &Self::mul(&x[i], &y[i]));
            }
        }
        sums
    }

    /// Starts an empty sum of products.
    fn product_sum() -> impl ProductSum<Self::T>
    where
        Self: Sized,
    {
        RingProductSum::<Self>(Self::zero())
    }

    #[inline]
    fn add_scaled_assign(x: &mut [Self::T], y: &[Self::T], a: &Self::T) {
        assert_eq!(x.len(), y.len());
        for (x, y) in x.iter_mut().zip(y) {
            Self::add_assign(x, &Self::mul(a, y));
        }
    }

    fn add_assign(x: &mut Self::T, y: &Self::T) {
        <Self::Additive as Magma>::operate_assign(x, y);
    }

    fn mul_assign(x: &mut Self::T, y: &Self::T) {
        <Self::Multiplicative as Magma>::operate_assign(x, y);
    }
}

pub trait Ring: SemiRing<Additive: Invertible> {
    /// additive inverse: $-$
    fn neg(x: &Self::T) -> Self::T {
        <Self::Additive as Invertible>::inverse(x)
    }
    /// additive right inversed operaion: $-$
    fn sub(x: &Self::T, y: &Self::T) -> Self::T {
        <Self::Additive as Invertible>::rinv_operate(x, y)
    }

    fn sub_assign(x: &mut Self::T, y: &Self::T) {
        <Self::Additive as Invertible>::rinv_operate_assign(x, y);
    }
}

impl<R> Ring for R where R: SemiRing<Additive: Invertible> {}

pub trait Field: Ring<Multiplicative: Invertible> {
    /// multiplicative inverse: $-$
    fn inv(x: &Self::T) -> Self::T {
        <Self::Multiplicative as Invertible>::inverse(x)
    }
    /// multiplicative right inversed operaion: $-$
    fn div(x: &Self::T, y: &Self::T) -> Self::T {
        <Self::Multiplicative as Invertible>::rinv_operate(x, y)
    }

    fn div_assign(x: &mut Self::T, y: &Self::T) {
        <Self::Multiplicative as Invertible>::rinv_operate_assign(x, y);
    }
}

impl<F> Field for F where F: Ring<Multiplicative: Invertible> {}

pub trait DotProduct: Sized + Clone + Zero + Add<Output = Self> + Mul<Output = Self> {
    /// See SemiRing::MIN_ROW_WIDTH. Keep specialized inner products by default.
    const MIN_ROW_WIDTH: Option<(usize, usize)> = None;

    /// Returns the multiplicative inverse of two when available.
    fn inverse_two() -> Option<Self> {
        None
    }

    /// Returns the modulus, the representation of one, and both slices as reduced residues.
    /// One is represented by 1 or by 2^32 modulo the modulus.
    fn residue_view<'a>(
        _input: &'a [Self],
        _output: &'a mut [Self],
    ) -> Option<(u32, u32, &'a [u32], &'a mut [u32])> {
        None
    }

    #[inline]
    fn add_scaled_assign(x: &mut [Self], y: &[Self], a: &Self) {
        assert_eq!(x.len(), y.len());
        for (x, y) in x.iter_mut().zip(y) {
            *x = x.clone() + a.clone() * y.clone();
        }
    }

    fn dot_product(x: &[Self], y: &[Self]) -> Self {
        assert_eq!(x.len(), y.len());
        x.iter()
            .zip(y)
            .fold(Self::zero(), |sum, (x, y)| sum + x.clone() * y.clone())
    }

    /// Computes one inner product per column.
    fn dot_product_batch<const N: usize>(x: &[[Self; N]], y: &[[Self; N]]) -> [Self; N] {
        assert_eq!(x.len(), y.len());
        let mut sums = std::array::from_fn(|_| Self::zero());
        for (x, y) in x.iter().zip(y) {
            for i in 0..N {
                sums[i] = sums[i].clone() + x[i].clone() * y[i].clone();
            }
        }
        sums
    }

    fn product_sum() -> impl ProductSum<Self> {
        Self::zero()
    }
}

macro_rules! impl_dot_product {
    ($($t:ty)*) => { $(impl DotProduct for $t {})* };
    ($width:literal, $simd:literal; $($t:ty)*) => {
        $(impl DotProduct for $t {
            const MIN_ROW_WIDTH: Option<(usize, usize)> = Some(($width, $simd));
        })*
    };
}
impl_dot_product!(u8 u16 u32 u128 i8 i16 i32 i128);
impl_dot_product!(8, 32; f32 f64);
impl_dot_product!(64, 8; u64 usize i64 isize);

impl<T> DotProduct for Wrapping<T> where
    Wrapping<T>: Clone + Zero + Add<Output = Wrapping<T>> + Mul<Output = Wrapping<T>>
{
}

/// A sum of products whose reduction can be deferred until the sum is read.
pub trait ProductSum<T>: Sized {
    /// Adds each left factor times its corresponding right factor.
    fn add_products<const N: usize>(&mut self, terms: [(&T, &T); N]);
    fn finish(self) -> T;

    /// Finishes a sum of at most `terms` products, possibly reduced between blocks,
    /// with the modulus returned by modular_view.
    fn finish_modular(self, _modulus: u32, _terms: usize) -> T {
        self.finish()
    }

    /// Exposes a modulus, raw factors, deferred sums, and the maximum number of products
    /// that can be added to a reduced sum before reducing again.
    fn modular_view<'a>(
        _factors: &'a [T],
        _sums: &'a mut [Self],
    ) -> Option<(u32, &'a [u32], &'a mut [u64], usize)> {
        None
    }
}

impl<T> ProductSum<T> for T
where
    T: DotProduct,
{
    fn add_products<const N: usize>(&mut self, terms: [(&T, &T); N]) {
        for (x, y) in terms {
            *self = self.clone() + x.clone() * y.clone();
        }
    }
    fn finish(self) -> T {
        self
    }
}

/// $+,\times$
pub struct AddMulOperation<T>
where
    T: DotProduct + One,
{
    _marker: PhantomData<fn() -> T>,
}
impl<T> SemiRing for AddMulOperation<T>
where
    T: DotProduct + One,
{
    type T = T;
    type Additive = AdditiveOperation<T>;
    type Multiplicative = MultiplicativeOperation<T>;
    const MIN_ROW_WIDTH: Option<(usize, usize)> = T::MIN_ROW_WIDTH;

    #[inline]
    fn inverse_two() -> Option<Self::T> {
        T::inverse_two()
    }

    #[inline]
    fn residue_view<'a>(
        input: &'a [T],
        output: &'a mut [T],
    ) -> Option<(u32, u32, &'a [u32], &'a mut [u32])> {
        T::residue_view(input, output)
    }

    #[inline]
    fn dot_product(x: &[Self::T], y: &[Self::T]) -> Self::T {
        T::dot_product(x, y)
    }

    #[inline]
    fn dot_product_batch<const N: usize>(x: &[[Self::T; N]], y: &[[Self::T; N]]) -> [Self::T; N] {
        T::dot_product_batch(x, y)
    }

    #[inline]
    fn product_sum() -> impl ProductSum<T> {
        T::product_sum()
    }

    #[inline]
    fn add_scaled_assign(x: &mut [Self::T], y: &[Self::T], a: &Self::T) {
        T::add_scaled_assign(x, y, a);
    }
}

struct RingProductSum<R>(R::T)
where
    R: SemiRing;

impl<R> ProductSum<R::T> for RingProductSum<R>
where
    R: SemiRing,
{
    fn add_products<const N: usize>(&mut self, terms: [(&R::T, &R::T); N]) {
        for (x, y) in terms {
            R::add_assign(&mut self.0, &R::mul(x, y));
        }
    }
    fn finish(self) -> R::T {
        self.0
    }
}
