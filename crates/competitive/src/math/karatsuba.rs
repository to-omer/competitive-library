use super::Zero;
use std::ops::{Add, Mul, Sub};

/// Polynomial multiplication over a ring, without roots of unity or division.
#[derive(Default)]
pub struct Karatsuba;

impl Karatsuba {
    /// Computes the full product in O(n^log₂3) operations and O(n) space
    /// for n = max(a.len(), b.len()). Intermediate sums must fit in T.
    pub fn convolve<T>(a: &[T], b: &[T]) -> Vec<T>
    where
        T: Clone + Zero + Add<Output = T> + Sub<Output = T> + Mul<Output = T>,
    {
        if a.is_empty() || b.is_empty() {
            return Vec::new();
        }
        let mut out = vec![T::zero(); a.len() + b.len() - 1];
        if a.len().min(b.len()) <= Self::BASE {
            schoolbook(a, b, &mut out);
            return out;
        }
        let mut n = a.len().max(b.len());
        let mut size = 0;
        while n > Self::BASE {
            n = n.div_ceil(2);
            size += 4 * n - 1;
        }
        Self::multiply(a, b, &mut out, &mut vec![T::zero(); size]);
        out
    }

    const BASE: usize = 64;

    fn multiply<T>(a: &[T], b: &[T], out: &mut [T], scratch: &mut [T])
    where
        T: Clone + Zero + Add<Output = T> + Sub<Output = T> + Mul<Output = T>,
    {
        if a.len().min(b.len()) <= Self::BASE {
            return schoolbook(a, b, out);
        }
        let m = a.len().max(b.len()).div_ceil(2);
        if a.len().min(b.len()) <= m {
            let (a0, a1, b0, b1) = if a.len() > m {
                (&a[..m], &a[m..], b, b)
            } else {
                (a, a, &b[..m], &b[m..])
            };
            Self::multiply(a0, b0, &mut out[..a0.len() + b0.len() - 1], scratch);
            let (high, rest) = scratch.split_at_mut(out.len() - m);
            high.fill(T::zero());
            Self::multiply(a1, b1, high, rest);
            for (z, x) in out[m..].iter_mut().zip(high) {
                *z = z.clone() + x.clone();
            }
            return;
        }
        let (a0, a1) = a.split_at(m);
        let (b0, b1) = b.split_at(m);
        Self::multiply(a0, b0, &mut out[..2 * m - 1], scratch);
        Self::multiply(a1, b1, &mut out[2 * m..], scratch);

        let (x, rest) = scratch.split_at_mut(m);
        let (y, rest) = rest.split_at_mut(m);
        let (cross, rest) = rest.split_at_mut(2 * m - 1);
        for (sum, lo, hi) in [(&mut *x, a0, a1), (&mut *y, b0, b1)] {
            for ((s, u), v) in sum.iter_mut().zip(lo).zip(hi) {
                *s = u.clone() + v.clone();
            }
            sum[hi.len()..].clone_from_slice(&lo[hi.len()..]);
        }
        cross.fill(T::zero());
        Self::multiply(x, y, cross, rest);
        for part in [&out[..2 * m - 1], &out[2 * m..]] {
            for (z, t) in cross.iter_mut().zip(part) {
                *z = z.clone() - t.clone();
            }
        }
        for (z, t) in out[m..].iter_mut().zip(cross) {
            *z = z.clone() + t.clone();
        }
    }
}

#[inline]
pub fn schoolbook<T>(a: &[T], b: &[T], out: &mut [T])
where
    T: Clone + Add<Output = T> + Mul<Output = T>,
{
    for (i, x) in a.iter().enumerate() {
        for (z, y) in out[i..i + b.len()].iter_mut().zip(b) {
            *z = z.clone() + x.clone() * y.clone();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        math::FormalPowerSeries,
        tools::{Xorshift, testutil::sample_usize},
    };

    // Upper triangular matrices with zero bottom row.
    #[derive(Debug, Clone, Copy, PartialEq)]
    struct Row(i64, i64);

    impl Zero for Row {
        fn zero() -> Self {
            Self(0, 0)
        }
    }
    impl Add for Row {
        type Output = Self;
        fn add(self, rhs: Self) -> Self {
            Self(self.0 + rhs.0, self.1 + rhs.1)
        }
    }
    impl Sub for Row {
        type Output = Self;
        fn sub(self, rhs: Self) -> Self {
            Self(self.0 - rhs.0, self.1 - rhs.1)
        }
    }
    impl Mul for Row {
        type Output = Self;
        fn mul(self, rhs: Self) -> Self {
            Self(self.0 * rhs.0, self.0 * rhs.1)
        }
    }

    #[test]
    fn test_karatsuba() {
        let mut rng = Xorshift::default();
        let lengths = sample_usize(&mut rng, 12, 0..=512, 8);
        for &n in &lengths {
            for &m in &lengths {
                let a: Vec<_> = rng
                    .random_iter((-100..=100, -100..=100))
                    .take(n)
                    .map(|(x, y)| Row(x, y))
                    .collect();
                let b: Vec<_> = rng
                    .random_iter((-100..=100, -100..=100))
                    .take(m)
                    .map(|(x, y)| Row(x, y))
                    .collect();
                let mut expected = vec![Row::zero(); if n == 0 || m == 0 { 0 } else { n + m - 1 }];
                for (i, &x) in a.iter().enumerate() {
                    for (j, &y) in b.iter().enumerate() {
                        expected[i + j] = expected[i + j] + x * y;
                    }
                }
                let [f, g] = [&a, &b].map(|x| FormalPowerSeries::<_>::from_vec(x.clone()));
                assert_eq!((&f * &g).data, expected);
                let [f, g] = [a, b].map(FormalPowerSeries::<_, ()>::from_vec);
                assert_eq!((&f * &g).data, expected);
            }
        }
    }
}
