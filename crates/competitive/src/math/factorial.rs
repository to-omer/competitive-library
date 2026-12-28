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
        if max_n < M::mod_into()
            && let Some([fact, inv_fact]) =
                progression_products_simd::<M, false>(max_n, MInt::one())
        {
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

/// Products of the first i factors for 0 <= i <= n, and their reciprocals.
/// The factors are first, first + 1, ... with zero counted as one,
/// or first - 1, first^2 - 1, ... when GEOMETRIC.
#[allow(dead_code)] // Only the FormalPowerSeries snippet uses this.
pub fn progression_products<M, const GEOMETRIC: bool>(n: usize, first: MInt<M>) -> [Vec<MInt<M>>; 2]
where
    M: MIntConvert<usize>,
{
    if let Some(result) = progression_products_simd::<M, GEOMETRIC>(n, first) {
        return result;
    }
    let mut product = vec![MInt::one(); n + 1];
    let mut inverse = product.clone();
    let mut x = first;
    let mut total = MInt::one();
    for (p, factor) in product.iter_mut().zip(&mut inverse).skip(1) {
        *factor = progression_factor::<M, GEOMETRIC>(x);
        total *= *factor;
        *p = total;
        x = if GEOMETRIC {
            x * first
        } else {
            x + MInt::one()
        };
    }
    total = total.inv();
    for x in inverse.iter_mut().rev() {
        total *= std::mem::replace(x, total);
    }
    [product, inverse]
}

fn progression_factor<M, const GEOMETRIC: bool>(x: MInt<M>) -> MInt<M>
where
    M: MIntConvert<usize>,
{
    if GEOMETRIC {
        x - MInt::one()
    } else if x.is_zero() {
        MInt::one()
    } else {
        x
    }
}

fn progression_products_simd<M, const GEOMETRIC: bool>(
    _n: usize,
    _first: MInt<M>,
) -> Option<[Vec<MInt<M>>; 2]>
where
    M: MIntConvert<usize>,
{
    #[cfg(target_arch = "x86_64")]
    if _n >= 24 * 8 && is_x86_feature_detected!("avx2") {
        // SAFETY: AVX2 is available on this CPU.
        return unsafe { progression_products_avx2::<M, GEOMETRIC>(_n, _first) };
    }
    None
}

#[cfg(target_arch = "x86_64")]
#[inline]
#[target_feature(enable = "avx2")]
fn progression_products_avx2<M, const GEOMETRIC: bool>(
    n: usize,
    first: MInt<M>,
) -> Option<[Vec<MInt<M>>; 2]>
where
    M: MIntConvert<usize>,
{
    use super::montgomery_simd::*;
    use std::arch::x86_64::*;
    const GROUPS: usize = 3;
    const WIDTH: usize = GROUPS * 8;
    let p = M::mod_into();
    let ratio = if GEOMETRIC { first } else { MInt::one() };
    let inv = if GEOMETRIC { first.inv() } else { MInt::one() };
    let mut constants = [ratio, inv, MInt::one()];
    let words = M::montgomery_words(&mut constants)?;
    let m = Montgomery::new(p as u32);
    let modulus = _mm256_set1_epi32(m.modulus as i32);
    let r = _mm256_set1_epi32(m.neg_inverse as i32);
    let step = _mm256_set1_epi32(words[0] as i32);
    let back = _mm256_set1_epi32(words[1] as i32);
    let one = _mm256_set1_epi32(words[2] as i32);
    let factor = |x| {
        if GEOMETRIC {
            sub_mod_256(x, one, modulus)
        } else {
            _mm256_blendv_epi8(x, one, _mm256_cmpeq_epi32(x, _mm256_setzero_si256()))
        }
    };
    let next = |x| {
        if GEOMETRIC {
            montgomery_mul_256_canon(x, step, r, modulus)
        } else {
            add_mod_256(x, one, modulus)
        }
    };
    let prev = |x| {
        if GEOMETRIC {
            montgomery_mul_256_canon(x, back, r, modulus)
        } else {
            sub_mod_256(x, one, modulus)
        }
    };
    let len = n / (WIDTH * 8) * 8;
    let end = WIDTH * len;
    let at = |i| {
        if GEOMETRIC {
            first.pow(i + 1)
        } else {
            first + MInt::from(i)
        }
    };
    let pack = |mut a: [MInt<M>; WIDTH]| {
        let raw = M::montgomery_words(&mut a).unwrap().first_chunk().unwrap();
        // SAFETY: WIDTH words fill exactly GROUPS registers.
        unsafe { std::mem::transmute::<[u32; WIDTH], [__m256i; GROUPS]>(*raw) }
    };
    let mut starts = pack(std::array::from_fn(|i| at(i * len)));
    let mut ends = starts;
    let mut partial = [one; GROUPS];
    // For p < 2^31, 0 <= a < 2p and 0 <= b < p, the unreduced product is below
    // (2p^2 + 2^32 p) / 2^32 < 2p. Canonicalize only when storing it.
    let norm = |x| _mm256_min_epu32(x, _mm256_sub_epi32(x, modulus));
    for _ in 0..len {
        for i in 0..GROUPS {
            partial[i] = montgomery_mul_256(partial[i], factor(ends[i]), r, modulus);
            ends[i] = next(ends[i]);
        }
    }
    let mut left = [MInt::one(); WIDTH];
    // SAFETY: GROUPS registers fill exactly WIDTH words.
    let partial =
        unsafe { std::mem::transmute::<[__m256i; GROUPS], [u32; WIDTH]>(partial.map(norm)) };
    M::montgomery_words(&mut left)
        .unwrap()
        .copy_from_slice(&partial);
    let mut right = left;
    let mut total = MInt::one();
    for v in &mut left {
        let x = total;
        total *= *v;
        *v = x;
    }
    let mut product = vec![MInt::zero(); n + 1];
    let mut inverse = vec![MInt::zero(); n + 1];
    let mut x = at(end);
    product[end] = total;
    for i in end + 1..=n {
        inverse[i] = progression_factor::<M, GEOMETRIC>(x);
        total *= inverse[i];
        product[i] = total;
        x = if GEOMETRIC {
            x * first
        } else {
            x + MInt::one()
        };
    }
    total = total.inv();
    for x in inverse[end + 1..].iter_mut().rev() {
        total *= std::mem::replace(x, total);
    }
    inverse[end] = total;
    for v in right.iter_mut().rev() {
        let x = total;
        total *= *v;
        *v = x;
    }
    let mut tile = [[one; GROUPS]; 8];
    let store = |tile: &[[__m256i; GROUPS]; 8], dst: &mut [u32], j: usize| {
        for i in 0..GROUPS {
            // SAFETY: the source has eight rows of WIDTH words. The destination
            // has WIDTH rows of len words and j is a multiple of eight below len.
            unsafe {
                transpose_eight(
                    tile.as_ptr().cast::<u32>().add(8 * i),
                    WIDTH,
                    dst.as_mut_ptr().add(8 * i * len + j),
                    len,
                );
            }
        }
    };
    let dst = &mut M::montgomery_words(&mut product).unwrap()[..end];
    let mut acc = pack(left);
    for j in (0..len).step_by(8) {
        for row in &mut tile {
            for i in 0..GROUPS {
                row[i] = norm(acc[i]);
                acc[i] = montgomery_mul_256(acc[i], factor(starts[i]), r, modulus);
                starts[i] = next(starts[i]);
            }
        }
        store(&tile, dst, j);
    }
    let dst = &mut M::montgomery_words(&mut inverse).unwrap()[..end];
    let mut acc = pack(right);
    for j in (0..len).step_by(8).rev() {
        for row in tile.iter_mut().rev() {
            for i in 0..GROUPS {
                ends[i] = prev(ends[i]);
                acc[i] = montgomery_mul_256(acc[i], factor(ends[i]), r, modulus);
                row[i] = norm(acc[i]);
            }
        }
        store(&tile, dst, j);
    }
    Some([product, inverse])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::num::montgomery::MontgomeryReduction32;

    struct Modulo<const P: u32>;
    impl<const P: u32> MontgomeryReduction32 for Modulo<P> {
        const MOD: u32 = P;
    }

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
        let fact = MemorizedFactorial::<Modulo<97>>::new(1024).fact;
        assert!(fact[97..].iter().all(Zero::is_zero));
    }

    #[test]
    fn test_progression_products() {
        fn check<const P: u32, const GEOMETRIC: bool>() {
            for n in [0, 1, 191, 192, 193, 383, 384, 385, 1023, 1024, 1025, 4097] {
                for first in [MInt::from(7usize), -MInt::one(), -MInt::from(n / 2)] {
                    if GEOMETRIC && first != MInt::from(7usize) {
                        continue;
                    }
                    let [prefix, inverse] = progression_products::<Modulo<P>, GEOMETRIC>(n, first);
                    assert_eq!(prefix.len(), n + 1);
                    assert_eq!(inverse.len(), n + 1);
                    let mut product = MInt::one();
                    let mut power = first;
                    for i in 0..=n {
                        assert_eq!(prefix[i], product);
                        assert_eq!(inverse[i] * product, MInt::one());
                        let factor = if GEOMETRIC {
                            power - MInt::one()
                        } else {
                            first + MInt::from(i)
                        };
                        if !factor.is_zero() {
                            product *= factor;
                        }
                        power *= first;
                    }
                }
            }
        }
        check::<1_073_741_789, false>();
        check::<1_073_741_789, true>();
        check::<2_147_483_647, false>();
        check::<2_147_483_647, true>();
    }
}
