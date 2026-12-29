use super::{AbelianGroup, AbelianMonoid, RangeBoundsExt, advise_huge_pages};
use std::{
    fmt,
    ops::{Range, RangeBounds},
};

/// Point updates and prefix products for a commutative monoid. A commutative
/// group also supports box products. For box updates and point queries,
/// store differences with `update_range` and read points with `accumulate`.
pub struct BinaryIndexedTree3D<M>
where
    M: AbelianMonoid,
{
    dim: [usize; 3],
    bit: Vec<M::T>,
}

impl<M> Clone for BinaryIndexedTree3D<M>
where
    M: AbelianMonoid,
{
    fn clone(&self) -> Self {
        Self {
            dim: self.dim,
            bit: self.bit.clone(),
        }
    }
}

impl<M> fmt::Debug for BinaryIndexedTree3D<M>
where
    M: AbelianMonoid<T: fmt::Debug>,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BinaryIndexedTree3D")
            .field("dim", &self.dim)
            .field("bit", &self.bit)
            .finish()
    }
}

impl<M> BinaryIndexedTree3D<M>
where
    M: AbelianMonoid,
{
    pub fn new(h: usize, w: usize, d: usize) -> Self {
        // An odd stride spreads power-of-two ancestors across cache sets.
        let mut bit = vec![M::unit(); if d == 0 { 0 } else { h * w * (d | 1) }];
        advise_huge_pages(&mut bit);
        Self {
            dim: [h, w, d],
            bit,
        }
    }

    /// Builds in O(h w d), visiting the cells in row-major order.
    pub fn from_fn(
        h: usize,
        w: usize,
        d: usize,
        mut f: impl FnMut(usize, usize, usize) -> M::T,
    ) -> Self {
        let mut tree = Self::new(h, w, d);
        if tree.bit.is_empty() {
            return tree;
        }
        let width = d | 1;
        for (i, plane) in tree.bit.chunks_exact_mut(w * width).enumerate() {
            for (j, row) in plane.chunks_exact_mut(width).enumerate() {
                for (k, cell) in row[..d].iter_mut().enumerate() {
                    *cell = f(i, j, k);
                }
            }
        }
        // Each axis is a Fenwick tree whose elements are contiguous blocks.
        for (n, stride) in [(width, 1), (w, width), (h, w * width)] {
            for block in tree.bit.chunks_exact_mut(n * stride) {
                for i in 0..n {
                    let parent = i | (i + 1);
                    if parent < n {
                        let (left, right) = block.split_at_mut(parent * stride);
                        for (a, b) in right.iter_mut().zip(&left[i * stride..(i + 1) * stride]) {
                            M::operate_assign(a, b);
                        }
                    }
                }
            }
        }
        tree
    }

    pub fn dimensions(&self) -> [usize; 3] {
        self.dim
    }

    pub fn update(&mut self, i: usize, j: usize, k: usize, value: M::T) {
        assert!(i < self.dim[0] && j < self.dim[1] && k < self.dim[2]);
        self.update_until(i, j, [(k, &value)], self.dim);
    }

    /// Product of [0, i) × [0, j) × [0, k).
    // Keep this separate so LLVM can vectorize array sums for RangeAddBinaryIndexedTree3D.
    #[inline(never)]
    pub fn accumulate0(&self, mut i: usize, j: usize, k: usize) -> M::T {
        assert!(i <= self.dim[0] && j <= self.dim[1] && k <= self.dim[2]);
        let [_, w, d] = self.dim;
        let mut acc = M::unit();
        while i > 0 {
            let mut y = j;
            while y > 0 {
                let offset = ((i - 1) * w + y - 1) * (d | 1);
                let mut z = k;
                while z > 0 {
                    M::operate_assign(&mut acc, &self.bit[offset + z - 1]);
                    z &= z - 1;
                }
                y &= y - 1;
            }
            i &= i - 1;
        }
        acc
    }

    pub fn accumulate(&self, i: usize, j: usize, k: usize) -> M::T {
        self.accumulate0(i + 1, j + 1, k + 1)
    }

    fn update_until<const N: usize>(
        &mut self,
        mut i: usize,
        j: usize,
        updates: [(usize, &M::T); N],
        end: [usize; 3],
    ) {
        let [_, w, d] = self.dim;
        while i < end[0] {
            let mut y = j;
            while y < end[1] {
                let offset = (i * w + y) * (d | 1);
                let row = &mut self.bit[offset..offset + end[2]];
                for (mut z, value) in updates {
                    while z < end[2] {
                        M::operate_assign(&mut row[z], value);
                        z |= z + 1;
                    }
                }
                y |= y + 1;
            }
            i |= i + 1;
        }
    }
}

impl<G> BinaryIndexedTree3D<G>
where
    G: AbelianGroup,
{
    pub fn fold<R0, R1, R2>(&self, x: R0, y: R1, z: R2) -> G::T
    where
        R0: RangeBounds<usize>,
        R1: RangeBounds<usize>,
        R2: RangeBounds<usize>,
    {
        let x = x.to_range_bounded(0, self.dim[0]).expect("invalid range");
        let y = y.to_range_bounded(0, self.dim[1]).expect("invalid range");
        let z = z.to_range_bounded(0, self.dim[2]).expect("invalid range");
        if x.is_empty() || y.is_empty() || z.is_empty() {
            return G::unit();
        }
        let [_, w, d] = self.dim;
        let mut acc = G::unit();
        let [cx, cy, cz] = [&x, &y, &z].map(|r| r.start & !mask(r));
        for (mut i, a) in [(x.end, false), (x.start, true)] {
            while i != cx {
                for (mut j, b) in [(y.end, false), (y.start, true)] {
                    while j != cy {
                        let offset = ((i - 1) * w + j - 1) * (d | 1);
                        let row = &self.bit[offset..offset + z.end];
                        let mut v = row[z.end - 1].clone();
                        let mut k = z.end & (z.end - 1);
                        while k != cz {
                            G::operate_assign(&mut v, &row[k - 1]);
                            k &= k - 1;
                        }
                        let mut k = z.start;
                        while k != cz {
                            G::rinv_operate_assign(&mut v, &row[k - 1]);
                            k &= k - 1;
                        }
                        if a == b {
                            G::operate_assign(&mut acc, &v);
                        } else {
                            G::rinv_operate_assign(&mut acc, &v);
                        }
                        j &= j - 1;
                    }
                }
                i &= i - 1;
            }
        }
        acc
    }

    pub fn get(&self, i: usize, j: usize, k: usize) -> G::T {
        self.fold(i..=i, j..=j, k..=k)
    }

    pub fn set(&mut self, i: usize, j: usize, k: usize, value: G::T) {
        self.update(i, j, k, G::rinv_operate(&value, &self.get(i, j, k)));
    }

    /// Apply a box update to a difference grid. Read points with
    /// `accumulate`. Differences and intermediate sums must fit in the value type.
    pub fn update_range<R0, R1, R2>(&mut self, x: R0, y: R1, z: R2, value: G::T)
    where
        R0: RangeBounds<usize>,
        R1: RangeBounds<usize>,
        R2: RangeBounds<usize>,
    {
        let x = x.to_range_bounded(0, self.dim[0]).expect("invalid range");
        let y = y.to_range_bounded(0, self.dim[1]).expect("invalid range");
        let z = z.to_range_bounded(0, self.dim[2]).expect("invalid range");
        if x.is_empty() || y.is_empty() || z.is_empty() {
            return;
        }
        let ranges = [&x, &y, &z];
        let end = std::array::from_fn(|i| {
            let r = ranges[i];
            // Both update paths cancel at and above their first common ancestor.
            (r.start | mask(r)).min(self.dim[i])
        });
        let inv = G::inverse(&value);
        for (i, a, b) in [(x.start, &value, &inv), (x.end, &inv, &value)] {
            for (j, v, neg) in [(y.start, a, b), (y.end, b, a)] {
                self.update_until(i, j, [(z.start, v), (z.end, neg)], end);
            }
        }
    }
}

// Bits above the highest differing bit are shared by both Fenwick paths.
fn mask(range: &Range<usize>) -> usize {
    usize::MAX >> (range.start ^ range.end).leading_zeros()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        algebra::AdditiveOperation,
        tools::{WithEmptySegment, Xorshift},
    };

    #[test]
    fn test_binary_indexed_tree_3d() {
        let mut rng = Xorshift::default();
        for h in 0..=12 {
            for w in 0..=12 {
                for d in 0..=12 {
                    let mut a = vec![vec![vec![0i64; d]; w]; h];
                    let mut bit =
                        BinaryIndexedTree3D::<AdditiveOperation<_>>::from_fn(h, w, d, |i, j, k| {
                            a[i][j][k] = rng.random(-100..=100);
                            a[i][j][k]
                        });
                    assert_eq!(bit.dimensions(), [h, w, d]);
                    assert_eq!(bit.fold(h..0, .., ..), 0);
                    for step in 0..256 {
                        if h * w * d > 0 {
                            let (i, j, k, v) = rng.random((..h, ..w, ..d, -100..=100));
                            if step % 2 == 0 {
                                bit.set(i, j, k, v);
                                a[i][j][k] = v;
                            } else {
                                bit.update(i, j, k, v);
                                a[i][j][k] += v;
                            }
                            assert_eq!(bit.get(i, j, k), a[i][j][k]);
                        }
                        let (l, r) = rng.random(WithEmptySegment(h));
                        let (b, t) = rng.random(WithEmptySegment(w));
                        let (p, q) = rng.random(WithEmptySegment(d));
                        let sum = a[l..r]
                            .iter()
                            .flat_map(|plane| &plane[b..t])
                            .flat_map(|row| &row[p..q])
                            .sum();
                        assert_eq!(bit.fold(l..r, b..t, p..q), sum);
                    }
                }
            }
        }
    }

    #[test]
    fn test_update_range() {
        let mut rng = Xorshift::default();
        for h in 0..=12 {
            for w in 0..=12 {
                for d in 0..=12 {
                    let mut bit = BinaryIndexedTree3D::<AdditiveOperation<i64>>::new(h, w, d);
                    let mut a = vec![vec![vec![0; d]; w]; h];
                    for step in 0..256 {
                        let ((l, r), (b, t), (p, q)) = if step == 0 {
                            ((0, h), (0, w), (0, d))
                        } else {
                            rng.random((
                                WithEmptySegment(h),
                                WithEmptySegment(w),
                                WithEmptySegment(d),
                            ))
                        };
                        let v = rng.random(-100..=100);
                        if step == 0 {
                            bit.update_range(.., .., .., v);
                        } else {
                            bit.update_range(l..r, b..t, p..q, v);
                        }
                        for plane in &mut a[l..r] {
                            for row in &mut plane[b..t] {
                                for x in &mut row[p..q] {
                                    *x += v;
                                }
                            }
                        }
                    }
                    bit.update_range(h..0, .., .., 1);
                    for (i, plane) in a.iter().enumerate() {
                        for (j, row) in plane.iter().enumerate() {
                            for (k, &v) in row.iter().enumerate() {
                                assert_eq!(bit.accumulate(i, j, k), v);
                            }
                        }
                    }
                }
            }
        }
    }
}
