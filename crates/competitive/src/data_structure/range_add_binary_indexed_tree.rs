use super::Zero;
use std::ops::{Add, Mul, Neg, Sub};

/// Adds to and sums half-open ranges. Indices, signed updates and intermediate
/// products and sums must be representable in `T`.
#[derive(Clone, Debug)]
pub struct RangeAddBinaryIndexedTree<T> {
    bit: Vec<(T, T)>,
    len: usize,
}

impl<T> RangeAddBinaryIndexedTree<T>
where
    T: Copy + Zero,
{
    pub fn new(len: usize) -> Self {
        Self {
            bit: vec![(T::zero(), T::zero()); Self::index(len) + 1],
            len,
        }
    }

    pub fn from_slice(values: &[T]) -> Self
    where
        T: Add<Output = T>,
    {
        let mut tree = Self::new(values.len());
        for (i, &value) in values.iter().enumerate() {
            let k = i + 1;
            let sum = tree.bit[Self::index(k)].1 + value;
            tree.bit[Self::index(k)].1 = sum;
            let j = k + (k & k.wrapping_neg());
            if j <= values.len() {
                let parent = &mut tree.bit[Self::index(j)].1;
                *parent = *parent + sum;
            }
        }
        tree
    }
}

impl<T> RangeAddBinaryIndexedTree<T>
where
    T: Copy + Zero + TryFrom<usize> + Add<Output = T> + Mul<Output = T>,
{
    pub fn update(&mut self, l: usize, r: usize, x: T)
    where
        T: Neg<Output = T>,
    {
        debug_assert!(l <= r && r <= self.len);
        if l == r {
            return;
        }
        // An endpoint (i, x) contributes x * (k - i) to every prefix ending at k > i.
        for (i, value) in [(l, x), (r, -x)] {
            let bias = -value * T::try_from(i).ok().unwrap();
            let mut k = i + 1;
            while k <= self.len {
                let cell = &mut self.bit[Self::index(k)];
                cell.0 = cell.0 + value;
                cell.1 = cell.1 + bias;
                k += k & k.wrapping_neg();
            }
        }
    }

    pub fn accumulate0(&self, k: usize) -> T {
        debug_assert!(k <= self.len);
        let mut i = k;
        let (mut slope, mut intercept) = (T::zero(), T::zero());
        while i != 0 {
            let (x, y) = self.bit[Self::index(i)];
            slope = slope + x;
            intercept = intercept + y;
            i &= i - 1;
        }
        slope * T::try_from(k).ok().unwrap() + intercept
    }

    pub fn accumulate(&self, k: usize) -> T {
        self.accumulate0(k + 1)
    }

    pub fn fold(&self, l: usize, r: usize) -> T
    where
        T: Sub<Output = T>,
    {
        self.accumulate0(r) - self.accumulate0(l)
    }
}

impl<T> RangeAddBinaryIndexedTree<T> {
    // Spread power-of-two ancestors across cache sets.
    fn index(k: usize) -> usize {
        k + (k >> 8)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::{WithEmptySegment, Xorshift, testutil::sequence_cases};

    #[test]
    fn test_range_add_binary_indexed_tree() {
        let mut rng = Xorshift::default();
        for mut values in sequence_cases(&mut Xorshift::default(), -1000i64..=1000, 0..=8193) {
            let n = values.len();
            let mut bit = RangeAddBinaryIndexedTree::from_slice(&values);
            for step in 0..1024 {
                let (l, r) = match step {
                    0 => (0, n),
                    1 => (n, n),
                    _ => rng.random(WithEmptySegment(n)),
                };
                let x = rng.random(-1000..=1000);
                bit.update(l, r, x);
                for value in &mut values[l..r] {
                    *value += x;
                }
                let (l, r) = rng.random(WithEmptySegment(n));
                assert_eq!(bit.fold(l, r), values[l..r].iter().sum());
            }
            let mut sum = 0;
            assert_eq!(bit.accumulate0(0), sum);
            for (i, value) in values.into_iter().enumerate() {
                sum += value;
                assert_eq!(bit.accumulate(i), sum);
            }
        }
    }
}
