use super::{MInt, MIntConvert, One, Zero};
#[cfg(target_arch = "x86_64")]
use super::{SimdBackend, simd_backend};

#[derive(Clone, Debug)]
pub struct MemorizedFactorial<M>
where
    M: MIntConvert<usize>,
{
    pub fact: Vec<MInt<M>>,
    pub inv_fact: Vec<MInt<M>>,
}

impl<M> MemorizedFactorial<M>
where
    M: MIntConvert<usize>,
{
    pub fn new(max_n: usize) -> Self {
        if max_n < 1024 {
            let mut fact = vec![MInt::one(); max_n + 1];
            let mut inv_fact = vec![MInt::one(); max_n + 1];
            for i in 2..=max_n {
                fact[i] = fact[i - 1] * MInt::from(i);
            }
            inv_fact[max_n] = fact[max_n].inv();
            for i in (3..=max_n).rev() {
                inv_fact[i - 1] = inv_fact[i] * MInt::from(i);
            }
            return Self { fact, inv_fact };
        }
        // SAFETY: simd_backend checks the features enabled by each version.
        crate::avx_helper!(@dispatch simd_backend, SimdBackend;
            unsafe { Self::new_avx512(max_n) },
            unsafe { Self::new_avx2(max_n) },
            Self::new_inner(max_n)
        )
    }

    pub fn combination(&self, n: usize, r: usize) -> MInt<M> {
        debug_assert!(n < self.fact.len());
        if r <= n {
            self.fact[n] * self.inv_fact[r] * self.inv_fact[n - r]
        } else {
            MInt::zero()
        }
    }

    pub fn permutation(&self, n: usize, r: usize) -> MInt<M> {
        debug_assert!(n < self.fact.len());
        if r <= n {
            self.fact[n] * self.inv_fact[n - r]
        } else {
            MInt::zero()
        }
    }

    pub fn homogeneous_product(&self, n: usize, r: usize) -> MInt<M> {
        debug_assert!(n + r < self.fact.len() + 1);
        if n == 0 && r == 0 {
            MInt::one()
        } else {
            self.combination(n + r - 1, r)
        }
    }

    pub fn inv(&self, n: usize) -> MInt<M> {
        debug_assert!(n < self.fact.len());
        debug_assert!(n > 0);
        self.inv_fact[n] * self.fact[n - 1]
    }

    crate::avx_helper!(@versions new_avx512, new_avx2;
        (max_n: usize) -> Self {
            Self::new_inner(max_n)
        }
    );

    #[inline(always)]
    fn new_inner(max_n: usize) -> Self {
        let mut fact = vec![MInt::one(); max_n + 1];
        let inv_fact = fill_factorials::<32, _>(&mut fact, MInt::clone_from);
        Self { fact, inv_fact }
    }
}

#[inline(always)]
pub fn fill_factorials<const WIDTH: usize, T>(fact: &mut [T], write: impl Fn(&mut T, &T)) -> Vec<T>
where
    T: Clone + From<usize> + One + std::ops::Div<Output = T>,
    for<'a> T: std::ops::AddAssign<&'a T> + std::ops::SubAssign<&'a T> + std::ops::MulAssign<&'a T>,
{
    const TILE: usize = 8;
    let Some(n) = fact.len().checked_sub(1) else {
        return Vec::new();
    };
    let one = T::one();
    let mut inverse = vec![one.clone(); n + 1];
    let len = n / WIDTH;
    // An odd number of cache lines keeps the transposed stores in different sets.
    let len = len.saturating_sub((len + 16) % 32);
    let end = len * WIDTH;
    let mut left: [_; WIDTH] = std::array::from_fn(|i| T::from(i * len));
    let mut right = left.clone();
    let mut products: [T; WIDTH] = std::array::from_fn(|_| T::one());
    for _ in 0..len {
        for (x, p) in right.iter_mut().zip(&mut products) {
            *x += &one;
            *p *= &*x;
        }
    }
    let mut inverses = products.clone();
    let mut total = T::one();
    for p in &mut products {
        let prefix = total.clone();
        total *= &*p;
        *p = prefix;
    }
    write(&mut fact[end], &total);
    for (i, x) in fact[end + 1..].iter_mut().enumerate() {
        total *= &T::from(end + i + 1);
        write(x, &total);
    }
    let mut inv = T::one() / total;
    for i in (end + 1..=n).rev() {
        inverse[i] = inv.clone();
        inv *= &T::from(i);
    }
    inverse[end] = inv.clone();
    for p in inverses.iter_mut().rev() {
        let suffix = inv.clone();
        inv *= &*p;
        *p = suffix;
    }
    // Each lane starts at (j * len)! and ends at ((j + 1) * len)!.
    let mut tile: [[T; WIDTH]; TILE] = std::array::from_fn(|_| products.clone());
    for i in (0..len).step_by(TILE) {
        for row in &mut tile {
            row.clone_from_slice(&products);
            for j in 0..WIDTH {
                left[j] += &one;
                products[j] *= &left[j];
            }
        }
        for j in 0..WIDTH {
            let start = j * len + i;
            for (dst, row) in fact[start..start + TILE].iter_mut().zip(&tile) {
                write(dst, &row[j]);
            }
        }
    }
    for i in (0..len).step_by(TILE).rev() {
        for row in tile.iter_mut().rev() {
            for j in 0..WIDTH {
                inverses[j] *= &right[j];
                right[j] -= &one;
            }
            row.clone_from_slice(&inverses);
        }
        for j in 0..WIDTH {
            let start = j * len + i;
            for (dst, row) in inverse[start..start + TILE].iter_mut().zip(&tile) {
                dst.clone_from(&row[j]);
            }
        }
    }
    inverse
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_factorials() {
        use crate::{num::mint_basic::MInt1000000007 as M, tools::Xorshift};
        let mut rng = Xorshift::default();
        let mut limits: Vec<_> = (0..100).map(|_| rng.random(1..=100usize)).collect();
        limits.extend([0, 1023, 1024, 1536]);
        for limit in limits {
            let fact = MemorizedFactorial::new(limit);
            let mut binom = vec![vec![M::new(0); limit + 2]; limit + 1];
            binom[0][0] = M::new(1);
            let mut product = M::new(1);
            for n in 0..=limit {
                if n > 0 {
                    product *= M::from(n);
                    binom[n][0] = M::new(1);
                    for k in 1..=n {
                        binom[n][k] = binom[n - 1][k - 1] + binom[n - 1][k];
                    }
                    assert_eq!(fact.inv(n) * M::from(n), M::new(1));
                }
                assert_eq!(fact.fact[n], product);
                assert_eq!(fact.fact[n] * fact.inv_fact[n], M::new(1));
                let k = rng.random(0..=limit + 1);
                assert_eq!(fact.combination(n, k), binom[n][k]);
                let expected: M = if k <= n {
                    (n - k + 1..=n).map(M::from).product()
                } else {
                    M::new(0)
                };
                assert_eq!(fact.permutation(n, k), expected);
            }
        }
    }
}
