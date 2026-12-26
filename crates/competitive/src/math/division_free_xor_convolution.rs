use super::{
    BitwiseandConvolve, BitwisexorConvolve, ConvolveSteps, Invertible, Ring, SubsetConvolve,
};

impl<R> BitwisexorConvolve<R>
where
    R: Ring<T: PartialEq, Additive: Invertible>,
{
    /// XOR convolution over a ring where two need not be invertible.
    /// For integers modulo 2^k, it is faster to transform in a type log2(len) bits wider
    /// and shift the result right by log2(len).
    pub fn convolve_without_division(mut a: Vec<R::T>, mut b: Vec<R::T>) -> Vec<R::T> {
        let len = a.len();
        assert_eq!(len, b.len());
        // In the basis y = 1 + x, x² = 1 becomes y² = 2y.
        BitwiseandConvolve::<R::Additive>::mobius_transform(&mut a);
        BitwiseandConvolve::<R::Additive>::mobius_transform(&mut b);
        let (mut x, width) = SubsetConvolve::<R>::transform(a, len);
        let (mut y, _) = SubsetConvolve::<R>::transform(b, len);
        for (mask, (x, y)) in x
            .chunks_exact_mut(width)
            .zip(y.chunks_exact_mut(width))
            .enumerate()
        {
            let rank = mask.count_ones() as usize;
            y[..=rank].reverse();
            // At rank d, each extra factor contributes two. Accumulating
            // from high degrees first keeps the usual n+1 columns.
            let mut sum = R::zero();
            for first in (0..=rank).rev() {
                let product = R::dot_product(&x[first..=rank], &y[..=rank - first]);
                sum = R::add(&R::add(&sum, &sum), &product);
                if rank + first < width {
                    x[rank + first].clone_from(&sum);
                }
            }
        }
        let mut result = SubsetConvolve::<R>::inverse_transform((x, width), len);
        BitwiseandConvolve::<R::Additive>::zeta_transform(&mut result);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        algebra::SemiRing,
        tools::{Xorshift, testutil::Triangular},
    };
    use std::num::Wrapping;

    #[test]
    fn wrapping_xor_product() {
        type R = Triangular<Wrapping<u32>>;
        let mut rng = Xorshift::default();
        for bits in 0..=11 {
            let n = 1 << bits;
            let mut value = || std::array::from_fn(|_| Wrapping(rng.random(..)));
            let a: Vec<_> = (0..n).map(|_| value()).collect();
            let b: Vec<_> = (0..n).map(|_| value()).collect();
            let mut expected = vec![R::zero(); n];
            for (i, x) in a.iter().enumerate() {
                for (j, y) in b.iter().enumerate() {
                    R::add_assign(&mut expected[i ^ j], &R::mul(x, y));
                }
            }
            assert_eq!(
                BitwisexorConvolve::<R>::convolve_without_division(a, b),
                expected
            );
        }
    }
}
