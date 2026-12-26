#[cfg(target_arch = "x86_64")]
use super::bitwise_simd;
use super::{ConvolveSteps, Group, Invertible, Monoid, Ring};
use std::marker::PhantomData;

pub struct BitwiseandConvolve<M> {
    _marker: PhantomData<fn() -> M>,
}

impl<M> BitwiseandConvolve<M>
where
    M: Monoid,
{
    /// $$g(m) = \sum_{n \mid m}f(n)$$
    pub fn zeta_transform(f: &mut [M::T]) {
        let k = f.len().trailing_zeros() as usize;
        assert!(f.len() == 1 << k);
        if k & 1 != 0 {
            for [x, y] in f.as_chunks_mut::<2>().0 {
                *x = M::operate(x, y);
            }
        }
        for i in (k & 1..k).step_by(2) {
            for chunk in f.chunks_exact_mut(4 << i) {
                let (left, right) = chunk.split_at_mut(2 << i);
                let (a, b) = left.split_at_mut(1 << i);
                let (c, d) = right.split_at_mut(1 << i);
                for (((a, b), c), d) in a.iter_mut().zip(b).zip(c).zip(d) {
                    let x = M::operate(a, b);
                    let y = M::operate(c, d);
                    *a = M::operate(&x, &y);
                    *b = M::operate(b, d);
                    *c = y;
                }
            }
        }
    }
}

impl<G> BitwiseandConvolve<G>
where
    G: Group,
{
    /// $$f(m) = \sum_{n \mid m}h(n)$$
    pub fn mobius_transform(f: &mut [G::T]) {
        let k = f.len().trailing_zeros() as usize;
        assert!(f.len() == 1 << k);
        let mut i = k;
        while i >= 2 {
            i -= 2;
            for chunk in f.chunks_exact_mut(4 << i) {
                let (left, right) = chunk.split_at_mut(2 << i);
                let (a, b) = left.split_at_mut(1 << i);
                let (c, d) = right.split_at_mut(1 << i);
                for (((a, b), c), d) in a.iter_mut().zip(b).zip(c).zip(d) {
                    let x = G::rinv_operate(a, c);
                    *c = G::rinv_operate(c, d);
                    *b = G::rinv_operate(b, d);
                    *a = G::rinv_operate(&x, b);
                }
            }
        }
        if k & 1 != 0 {
            for [x, y] in f.as_chunks_mut::<2>().0 {
                *x = G::rinv_operate(x, y);
            }
        }
    }
}

impl<R> ConvolveSteps for BitwiseandConvolve<R>
where
    R: Ring<T: PartialEq, Additive: Invertible>,
{
    type T = Vec<R::T>;
    type F = Vec<R::T>;

    fn length(t: &Self::T) -> usize {
        t.len()
    }

    fn transform(mut t: Self::T, _len: usize) -> Self::F {
        BitwiseandConvolve::<R::Additive>::zeta_transform(&mut t);
        t
    }

    fn inverse_transform(mut f: Self::F, _len: usize) -> Self::T {
        BitwiseandConvolve::<R::Additive>::mobius_transform(&mut f);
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
        if bitwise_simd::convolve::<R, { bitwise_simd::AND }>(&mut a, &mut b).is_some() {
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

pub struct OnlineSupersetZetaTransform<M>
where
    M: Monoid,
{
    data: Vec<M::T>,
}

impl<M> OnlineSupersetZetaTransform<M>
where
    M: Monoid,
{
    pub fn new(size: usize) -> Self {
        Self {
            data: Vec::with_capacity(size),
        }
    }

    pub fn push(&mut self, x: M::T) {
        let i = self.data.len();
        self.data.push(x);
        let mut k = 0;
        while i >> k & 1 == 1 {
            let size = 1 << k;
            let chunk = &mut self.data[i - (size * 2 - 1)..];
            let (x, y) = chunk.split_at_mut(size);
            for (x, y) in x.iter_mut().zip(y.iter()) {
                M::operate_assign(x, y);
            }
            k += 1;
        }
    }

    pub fn get(&self, index: usize) -> M::T {
        let mut cur = self.data.len();
        let mut s = M::unit();
        while cur != 0 {
            let d = cur.trailing_zeros() as usize;
            let base = cur ^ (1 << d);
            if (!base & index) >> d == 0 {
                let mask = (1 << d) - 1;
                s = M::operate(&self.data[base ^ ((index ^ base) & mask)], &s);
            }
            cur = base;
        }
        s
    }
}

pub struct OnlineSupersetMobiusTransform<M>
where
    M: Group,
{
    data: Vec<M::T>,
    len: usize,
}

impl<M> OnlineSupersetMobiusTransform<M>
where
    M: Group,
{
    pub fn new(size: usize) -> Self {
        let mut data = Vec::with_capacity(size);
        data.push(M::unit());
        Self { data, len: 0 }
    }

    /// Returns each recovered value from `2^k` superset-zeta coefficients in descending order.
    pub fn push(&mut self, x: M::T) -> M::T {
        let i = self.len;
        let size = i & i.wrapping_neg();
        let mut half = 1;
        while half < size / 2 {
            let chunk = &mut self.data[i - half * 4..i];
            let (left, right) = chunk.split_at_mut(half * 2);
            let (a, b) = left.split_at_mut(half);
            let (c, d) = right.split_at_mut(half);
            for (((a, b), c), d) in a.iter().zip(b).zip(c).zip(d) {
                let x = M::operate(d, c);
                *c = M::operate(c, a);
                *d = M::operate(&x, b);
            }
            half <<= 2;
        }
        if half < size {
            let chunk = &mut self.data[i - half * 2..i];
            let (left, right) = chunk.split_at_mut(half);
            for (x, y) in left.iter().zip(right) {
                *y = M::operate(y, x);
            }
        }
        let size = size.min(i - size);
        if i == self.data.len() {
            let offset = i ^ (1 << i.ilog2());
            let count = size.max(1);
            if self.data.capacity() < i + count {
                let additional = ((i + 1) / 3 + 1).min(i - offset * 2);
                self.data.reserve_exact(additional);
            }
            self.data.extend_from_within(offset..offset + count);
        }
        let chunk = &mut self.data[i - size..i + size];
        let (left, right) = chunk.split_at_mut(size);
        for (x, y) in left.iter().zip(right) {
            *y = M::operate(x, y);
        }
        let x = M::rinv_operate(&x, &self.data[i]);
        self.data[i] = x.clone();
        self.len += 1;
        x
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        algebra::{AddMulOperation, AdditiveOperation, FixedPermutationOperation},
        rand,
        tools::{
            Xorshift,
            testutil::{exhaustive_sequences, sequence_cases},
        },
    };

    const A: i64 = 100_000;
    const PERMUTATIONS: [[usize; 3]; 6] = [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ];

    #[test]
    fn test_bitwiseand_convolve() {
        let mut rng = Xorshift::default();

        for k in 0..12 {
            let n = 1 << k;
            rand!(rng, mut f: [-A..A; n]);
            let mut g = vec![0i64; n];
            let h = f.clone();
            for (s, f) in f.iter().enumerate() {
                for (t, g) in g.iter_mut().enumerate() {
                    if s | t == s {
                        *g += f;
                    }
                }
            }
            BitwiseandConvolve::<AdditiveOperation<i64>>::zeta_transform(&mut f);
            assert_eq!(f, g);
            BitwiseandConvolve::<AdditiveOperation<i64>>::mobius_transform(&mut f);
            assert_eq!(f, h);

            rand!(rng, f: [-A..A; n], g: [-A..A; n]);
            let mut h = vec![0i64; n];
            for i in 0..n {
                for j in 0..n {
                    h[i & j] += f[i] * g[j];
                }
            }
            let i = BitwiseandConvolve::<AddMulOperation<i64>>::convolve(f, g);
            assert_eq!(h, i);
        }
    }

    #[test]
    fn test_online_superset_zeta_transform() {
        let mut rng = Xorshift::default();
        for k in 0..12 {
            let n = 1 << k;
            rand!(rng, f: [-A..A; n]);
            let mut ost = OnlineSupersetZetaTransform::<AdditiveOperation<i64>>::new(0);
            for i in 0..n {
                ost.push(f[i]);
                let mut g: Vec<_> = f[..=i]
                    .iter()
                    .cloned()
                    .chain(std::iter::repeat_n(0, n - i - 1))
                    .collect();
                BitwiseandConvolve::<AdditiveOperation<i64>>::zeta_transform(&mut g);
                for (j, &g) in g.iter().enumerate() {
                    assert_eq!(ost.get(j), g);
                }
            }
        }
    }

    #[test]
    fn test_noncommutative_transforms() {
        for n in [1, 2, 4] {
            for values in exhaustive_sequences(PERMUTATIONS, n..=n) {
                let mut actual = values.clone();
                BitwiseandConvolve::<FixedPermutationOperation<3>>::zeta_transform(&mut actual);
                let mut online =
                    OnlineSupersetZetaTransform::<FixedPermutationOperation<3>>::new(0);
                for len in 0..=n {
                    for (query, &actual) in actual.iter().enumerate() {
                        let mut expected = [0, 1, 2];
                        for (mask, p) in values[..len].iter().enumerate() {
                            if mask & query == query {
                                expected = [expected[p[0]], expected[p[1]], expected[p[2]]];
                            }
                        }
                        assert_eq!(online.get(query), expected);
                        if len == n {
                            assert_eq!(actual, expected);
                        }
                    }
                    if let Some(&value) = values.get(len) {
                        online.push(value);
                    }
                }
                BitwiseandConvolve::<FixedPermutationOperation<3>>::mobius_transform(&mut actual);
                assert_eq!(actual, values);
            }
        }
    }

    #[test]
    fn test_online_superset_mobius_transform() {
        let mut rng = Xorshift::default();
        let cases =
            exhaustive_sequences(0..6i64, 0..=4).chain(sequence_cases(&mut rng, -A..=A, 0..=2048));
        for mut values in cases {
            values.resize(values.len().next_power_of_two(), 0);
            let mut sums = OnlineSupersetMobiusTransform::<AdditiveOperation<i64>>::new(0);
            let mut compositions =
                OnlineSupersetMobiusTransform::<FixedPermutationOperation<3>>::new(0);
            for index in (0..values.len()).rev() {
                let mut sum = 0;
                let mut composition = [0, 1, 2];
                let mut mask = index;
                while mask < values.len() {
                    sum += values[mask];
                    let p = PERMUTATIONS[values[mask].rem_euclid(6) as usize];
                    composition = [composition[p[0]], composition[p[1]], composition[p[2]]];
                    mask = (mask + 1) | index;
                }
                assert_eq!(sums.push(sum), values[index]);
                assert_eq!(
                    compositions.push(composition),
                    PERMUTATIONS[values[index].rem_euclid(6) as usize]
                );
            }
        }
    }
}
