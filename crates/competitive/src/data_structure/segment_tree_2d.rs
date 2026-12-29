use super::{AbelianMonoid, RangeBoundsExt, advise_huge_pages};
use std::{fmt, ops::RangeBounds};

/// Dense grid with point assignment and commutative rectangle products in O(log H log W).
/// Use this tree for operations without inverses or O(1) point reads.
/// For sums in a commutative group, `BinaryIndexedTree2D` is faster and uses less memory.
pub struct SegmentTree2D<M>
where
    M: AbelianMonoid,
{
    h: usize,
    w: usize,
    seg: Vec<M::T>,
}

impl<M> Clone for SegmentTree2D<M>
where
    M: AbelianMonoid,
{
    fn clone(&self) -> Self {
        Self {
            h: self.h,
            w: self.w,
            seg: self.seg.clone(),
        }
    }
}

impl<M> fmt::Debug for SegmentTree2D<M>
where
    M: AbelianMonoid<T: fmt::Debug>,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SegmentTree2D")
            .field("h", &self.h)
            .field("w", &self.w)
            .field("seg", &self.seg)
            .finish()
    }
}

impl<M> SegmentTree2D<M>
where
    M: AbelianMonoid,
{
    pub fn new(h: usize, w: usize) -> Self {
        let mut seg = vec![M::unit(); 2 * h * (2 * w).saturating_sub(1)];
        advise_huge_pages(&mut seg);
        Self { h, w, seg }
    }

    pub fn from_fn(h: usize, w: usize, mut f: impl FnMut(usize, usize) -> M::T) -> Self {
        let mut tree = Self::new(h, w);
        if tree.seg.is_empty() {
            return tree;
        }
        let seg = &mut tree.seg;
        // Omit column zero so power-of-two widths do not alias cache sets.
        let stride = 2 * w - 1;
        for i in 0..h {
            let row = (i + h) * stride - 1;
            for j in 0..w {
                seg[row + w + j] = f(i, j);
            }
            for j in (1..w).rev() {
                seg[row + j] = M::operate(&seg[row + 2 * j], &seg[row + 2 * j + 1]);
            }
        }
        for i in (1..h).rev() {
            let (above, below) = seg.split_at_mut(2 * i * stride);
            let (left, right) = below.split_at(stride);
            for ((p, l), r) in above[i * stride..].iter_mut().zip(left).zip(right) {
                *p = M::operate(l, r);
            }
        }
        tree
    }

    pub fn get(&self, i: usize, j: usize) -> M::T {
        assert!(i < self.h && j < self.w);
        self.seg[(i + self.h) * (2 * self.w - 1) + j + self.w - 1].clone()
    }

    pub fn set(&mut self, i: usize, j: usize, value: M::T) {
        assert!(i < self.h && j < self.w);
        let stride = 2 * self.w - 1;
        let mut i = i + self.h;
        let j = j + self.w;
        let row = i * stride - 1;
        self.seg[row + j] = value;
        let mut k = j >> 1;
        while k > 0 {
            self.seg[row + k] = M::operate(&self.seg[row + 2 * k], &self.seg[row + 2 * k + 1]);
            k >>= 1;
        }
        i >>= 1;
        while i > 0 {
            let row = i * stride;
            let mut k = j;
            while k > 0 {
                let child = 2 * row + k - 1;
                self.seg[row + k - 1] = M::operate(&self.seg[child], &self.seg[child + stride]);
                k >>= 1;
            }
            i >>= 1;
        }
    }

    pub fn update(&mut self, i: usize, j: usize, value: M::T) {
        self.set(i, j, M::operate(&self.get(i, j), &value));
    }

    pub fn clear(&mut self, i: usize, j: usize) {
        self.set(i, j, M::unit());
    }

    pub fn fold<R0, R1>(&self, rows: R0, cols: R1) -> M::T
    where
        R0: RangeBounds<usize>,
        R1: RangeBounds<usize>,
    {
        let rows = rows.to_range_bounded(0, self.h).expect("invalid range");
        let cols = cols.to_range_bounded(0, self.w).expect("invalid range");
        let mut product = M::unit();
        if !rows.is_empty() && !cols.is_empty() {
            let mut indices = [0; 2 * usize::BITS as usize];
            let mut n = 0;
            cover(self.w + cols.start, self.w + cols.end, |j| {
                indices[n] = j;
                n += 1;
            });
            cover(self.h + rows.start, self.h + rows.end, |i| {
                let row = i * (2 * self.w - 1) - 1;
                for &j in &indices[..n] {
                    M::operate_assign(&mut product, &self.seg[row + j]);
                }
            });
        }
        product
    }

    pub fn fold_all(&self) -> M::T {
        if self.seg.is_empty() {
            M::unit()
        } else {
            self.seg[2 * self.w - 1].clone()
        }
    }
}

#[inline]
fn cover(mut l: usize, mut r: usize, mut f: impl FnMut(usize)) {
    let mid = r & (usize::MAX << ((l - 1) ^ r).ilog2());
    while l < mid {
        f(l >> l.trailing_zeros());
        l += l & l.wrapping_neg();
    }
    while r > mid {
        f((r >> r.trailing_zeros()) - 1);
        r &= r - 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        algebra::AdditiveOperation,
        tools::{WithEmptySegment, Xorshift},
    };

    #[test]
    fn test_segment_tree_2d() {
        let mut rng = Xorshift::default();
        for h in 0..=32 {
            for w in 0..=32 {
                let mut a = vec![vec![0; w]; h];
                let mut tree = SegmentTree2D::<AdditiveOperation<i64>>::from_fn(h, w, |i, j| {
                    a[i][j] = rng.random(-100..=100);
                    a[i][j]
                });
                for step in 0..256 {
                    if step > 0 && h * w > 0 {
                        let (i, j) = rng.random((..h, ..w));
                        let x = rng.random(-100..=100);
                        match step % 3 {
                            0 => {
                                tree.set(i, j, x);
                                a[i][j] = x;
                            }
                            1 => {
                                tree.update(i, j, x);
                                a[i][j] += x;
                            }
                            _ => {
                                tree.clear(i, j);
                                a[i][j] = 0;
                            }
                        }
                        assert_eq!(tree.get(i, j), a[i][j]);
                    }
                    let (l, r) = rng.random(WithEmptySegment(h));
                    let (b, t) = rng.random(WithEmptySegment(w));
                    let sum = a[l..r].iter().flat_map(|row| &row[b..t]).sum();
                    assert_eq!(tree.fold(l..r, b..t), sum);
                }
                assert_eq!(tree.fold(h..0, ..), 0);
                assert_eq!(tree.fold(.., ..), a.iter().flatten().sum());
                assert_eq!(tree.fold_all(), a.iter().flatten().sum());
            }
        }
    }
}
