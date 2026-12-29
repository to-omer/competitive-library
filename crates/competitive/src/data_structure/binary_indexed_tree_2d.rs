use super::{AbelianGroup, AbelianMonoid, RangeBoundsExt, advise_huge_pages};
use std::fmt::{self, Debug, Formatter};
use std::ops::{Range, RangeBounds};

/// Point updates and prefix products for a commutative monoid.
/// A commutative group also supports rectangle products. Prefer this smaller,
/// faster tree for group sums. Use `SegmentTree2D` for rectangle products
/// without inverses or O(1) point reads. Use
/// `SparseBinaryIndexedTree2D` when the grid is too large to store.
pub struct BinaryIndexedTree2D<M>
where
    M: AbelianMonoid,
{
    h: usize,
    w: usize,
    bit: Vec<M::T>,
}

impl<M> Clone for BinaryIndexedTree2D<M>
where
    M: AbelianMonoid,
{
    fn clone(&self) -> Self {
        Self {
            h: self.h,
            w: self.w,
            bit: self.bit.clone(),
        }
    }
}

impl<M> Debug for BinaryIndexedTree2D<M>
where
    M: AbelianMonoid<T: Debug>,
{
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.debug_struct("BinaryIndexedTree2D")
            .field("h", &self.h)
            .field("w", &self.w)
            .field("bit", &self.bit)
            .finish()
    }
}

impl<M> BinaryIndexedTree2D<M>
where
    M: AbelianMonoid,
{
    #[inline]
    pub fn new(h: usize, w: usize) -> Self {
        let mut bit = vec![M::unit(); row_offset(h, w)];
        advise_huge_pages(&mut bit);
        Self { h, w, bit }
    }

    /// Builds in O(h w), visiting the cells in row-major order.
    pub fn from_fn(h: usize, w: usize, mut f: impl FnMut(usize, usize) -> M::T) -> Self {
        let mut tree = Self::new(h, w);
        if tree.bit.is_empty() {
            return tree;
        }
        for i in 0..h {
            for j in 0..w {
                let (x, y, _, width) = tree.axes(i, j);
                tree.bit[row_offset(x, width) + y] = f(i, j);
            }
        }
        let (rows, cols) = (h.max(w), h.min(w));
        for i in 0..rows {
            let offset = row_offset(i, cols);
            let row = &mut tree.bit[offset..offset + cols];
            for j in 0..cols {
                let parent = j | (j + 1);
                if parent < cols {
                    let (left, right) = row.split_at_mut(parent);
                    M::operate_assign(&mut right[0], &left[j]);
                }
            }
        }
        for i in 0..rows {
            let parent = i | (i + 1);
            if parent < rows {
                let (top, bottom) = tree.bit.split_at_mut(row_offset(parent, cols));
                let offset = row_offset(i, cols);
                for (a, b) in bottom.iter_mut().zip(&top[offset..offset + cols]) {
                    M::operate_assign(a, b);
                }
            }
        }
        tree
    }

    pub fn dimensions(&self) -> [usize; 2] {
        [self.h, self.w]
    }

    /// fold [0, i) x [0, j)
    // Keep this separate so LLVM can vectorize array sums for RangeAddBinaryIndexedTree2D.
    #[inline(never)]
    pub fn accumulate0(&self, i: usize, j: usize) -> M::T {
        assert!(i <= self.h && j <= self.w);
        let (mut i, j, _, w) = self.axes(i, j);
        if j == 0 {
            return M::unit();
        }
        let mut acc = M::unit();
        while i > 0 {
            let offset = row_offset(i - 1, w);
            let row = &self.bit[offset..offset + j];
            M::operate_assign(&mut acc, &row[j - 1]);
            let mut y = j & (j - 1);
            while y > 0 {
                M::operate_assign(&mut acc, &row[y - 1]);
                y &= y - 1;
            }
            i &= i - 1;
        }
        acc
    }
    #[inline]
    /// fold [0, i] x [0, j]
    pub fn accumulate(&self, i: usize, j: usize) -> M::T {
        self.accumulate0(i + 1, j + 1)
    }
    #[inline]
    pub fn update(&mut self, i: usize, j: usize, value: M::T) {
        assert!(i < self.h && j < self.w);
        let (i, j, h, w) = self.axes(i, j);
        self.update_until(i, [(j, &value)], h, w, w);
    }

    fn update_until<const N: usize>(
        &mut self,
        mut i: usize,
        updates: [(usize, &M::T); N],
        end_i: usize,
        end_j: usize,
        width: usize,
    ) {
        while i < end_i {
            let offset = row_offset(i, width);
            let row = &mut self.bit[offset..offset + end_j];
            for (mut j, value) in updates {
                while j < end_j {
                    M::operate_assign(&mut row[j], value);
                    j |= j + 1;
                }
            }
            i |= i + 1;
        }
    }

    // Keep the shorter axis inside each row to limit power-of-two strides.
    fn axes<T>(&self, i: T, j: T) -> (T, T, usize, usize) {
        if self.h < self.w {
            (j, i, self.w, self.h)
        } else {
            (i, j, self.h, self.w)
        }
    }
}

impl<G> BinaryIndexedTree2D<G>
where
    G: AbelianGroup,
{
    #[inline]
    pub fn fold<R0, R1>(&self, rows: R0, cols: R1) -> G::T
    where
        R0: RangeBounds<usize>,
        R1: RangeBounds<usize>,
    {
        let rows = rows.to_range_bounded(0, self.h).expect("invalid range");
        let cols = cols.to_range_bounded(0, self.w).expect("invalid range");
        if rows.is_empty() || cols.is_empty() {
            return G::unit();
        }
        let (rows, cols, _, w) = self.axes(rows, cols);
        // The first prefix path stops at the first shared node of both paths.
        let mut top = rows.start;
        let mut acc = G::unit();
        for (mut i, neg) in [(rows.end, false), (rows.start, true)] {
            while i > top {
                let offset = row_offset(i - 1, w);
                let row = &self.bit[offset..offset + cols.end];
                let mut v = row[cols.end - 1].clone();
                let mut j = cols.end & (cols.end - 1);
                while j > cols.start {
                    G::operate_assign(&mut v, &row[j - 1]);
                    j &= j - 1;
                }
                let left = j;
                let mut j = cols.start;
                while j != left {
                    G::rinv_operate_assign(&mut v, &row[j - 1]);
                    j &= j - 1;
                }
                if neg {
                    G::rinv_operate_assign(&mut acc, &v);
                } else {
                    G::operate_assign(&mut acc, &v);
                }
                i &= i - 1;
            }
            top = i;
        }
        acc
    }

    #[inline]
    pub fn get(&self, i: usize, j: usize) -> G::T {
        self.fold(i..=i, j..=j)
    }
    #[inline]
    pub fn set(&mut self, i: usize, j: usize, x: G::T) {
        let y = G::inverse(&self.get(i, j));
        let z = G::operate(&y, &x);
        self.update(i, j, z);
    }

    /// Apply a rectangle update to a difference grid. Read points with
    /// `accumulate`. Differences and intermediate sums must fit in the value type.
    pub fn update_range<R0, R1>(&mut self, rows: R0, cols: R1, value: G::T)
    where
        R0: RangeBounds<usize>,
        R1: RangeBounds<usize>,
    {
        let rows = rows.to_range_bounded(0, self.h).expect("invalid range");
        let cols = cols.to_range_bounded(0, self.w).expect("invalid range");
        if rows.is_empty() || cols.is_empty() {
            return;
        }
        let (rows, cols, h, w) = self.axes(rows, cols);
        // The two updates cancel at and above their first common ancestor.
        let bottom = (rows.start | mask(&rows)).min(h);
        let right = (cols.start | mask(&cols)).min(w);
        let inv = G::inverse(&value);
        for (i, a, b) in [(rows.start, &value, &inv), (rows.end, &inv, &value)] {
            self.update_until(i, [(cols.start, a), (cols.end, b)], bottom, right, w);
        }
    }
}

// Bits above the highest differing bit are shared by both Fenwick paths.
fn mask(range: &Range<usize>) -> usize {
    usize::MAX >> (range.start ^ range.end).leading_zeros()
}

// Skew row starts to spread Fenwick ancestors across cache sets.
fn row_offset(i: usize, w: usize) -> usize {
    let start = i * w;
    start + start / 256
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        algebra::{AdditiveOperation, MaxOperation},
        tools::{WithEmptySegment, Xorshift},
    };
    use std::num::Wrapping;

    const A: u64 = 1_000_000_000;
    const B: i64 = 1_000_000_000;

    #[test]
    fn test_binary_indexed_tree_2d() {
        let mut rng = Xorshift::default();
        for _ in 0..16 {
            let h = rng.rand(80) as usize + 1;
            let w = rng.rand(80) as usize + 1;
            let q = rng.rand(4_000) as usize + 1_000;
            let mut bit = BinaryIndexedTree2D::<AdditiveOperation<_>>::new(h, w);
            let mut arr = vec![vec![0; w]; h];
            for (i, j, v) in rng.random_iter((..h, ..w, ..A)).take(q) {
                bit.update(i, j, v);
                arr[i][j] += v;
            }
            for arr in arr.iter_mut() {
                for j in 0..w - 1 {
                    arr[j + 1] += arr[j];
                }
            }
            for i in 0..h - 1 {
                let [a, b] = arr.get_disjoint_mut([i + 1, i]).unwrap();
                for (a, b) in a.iter_mut().zip(b) {
                    *a += *b;
                }
            }
            for (i, arr) in arr.iter().enumerate() {
                for (j, a) in arr.iter().cloned().enumerate() {
                    assert_eq!(bit.accumulate(i, j), a);
                }
            }

            let mut bit = BinaryIndexedTree2D::<MaxOperation<_>>::new(h, w);
            let mut arr = vec![vec![0; w]; h];
            for (i, j, v) in rng.random_iter((..h, ..w, ..A)).take(q) {
                bit.update(i, j, v);
                arr[i][j] = std::cmp::max(arr[i][j], v);
            }
            for arr in arr.iter_mut() {
                for j in 0..w - 1 {
                    arr[j + 1] = std::cmp::max(arr[j + 1], arr[j]);
                }
            }
            for i in 0..h - 1 {
                let [a, b] = arr.get_disjoint_mut([i + 1, i]).unwrap();
                for (a, b) in a.iter_mut().zip(b) {
                    *a = std::cmp::max(*a, *b);
                }
            }
            for (i, arr) in arr.iter().enumerate() {
                for (j, a) in arr.iter().cloned().enumerate() {
                    assert_eq!(bit.accumulate(i, j), a);
                }
            }
        }
    }

    #[test]
    fn test_group_binary_indexed_tree2d() {
        for (h, w) in [(0, 0), (0, 3), (2, 0)] {
            let bit = BinaryIndexedTree2D::<AdditiveOperation<i64>>::new(h, w);
            assert_eq!(bit.fold(.., ..), 0);
        }
        for (row, column) in (0..2).flat_map(|row| (0..3).map(move |column| (row, column))) {
            for change in [Wrapping(0u8), Wrapping(1), Wrapping(u8::MAX)] {
                for replace in [false, true] {
                    let mut values = [
                        [Wrapping(0u8), Wrapping(1), Wrapping(127)],
                        [Wrapping(128), Wrapping(254), Wrapping(255)],
                    ];
                    let mut bit =
                        BinaryIndexedTree2D::<AdditiveOperation<_>>::from_fn(2, 3, |i, j| {
                            values[i][j]
                        });
                    if replace {
                        bit.set(row, column, change);
                        values[row][column] = change;
                    } else {
                        bit.update(row, column, change);
                        values[row][column] += change;
                    }
                    for (i, row) in values.iter().enumerate() {
                        for (j, &value) in row.iter().enumerate() {
                            assert_eq!(bit.get(i, j), value);
                        }
                    }
                    for top in 0..=2 {
                        for bottom in top..=2 {
                            for left in 0..=3 {
                                for right in left..=3 {
                                    let expected: Wrapping<u8> = values[top..bottom]
                                        .iter()
                                        .flat_map(|row| &row[left..right])
                                        .sum();
                                    assert_eq!(bit.fold(top..bottom, left..right), expected);
                                }
                            }
                        }
                    }
                }
            }
        }
        let mut rng = Xorshift::default();
        for _ in 0..32 {
            let h = rng.rand(32) as usize;
            let w = rng.rand(32) as usize;
            let mut values = vec![vec![0; w]; h];
            let mut bit = BinaryIndexedTree2D::<AdditiveOperation<i64>>::from_fn(h, w, |i, j| {
                values[i][j] = rng.random(-100..=100);
                values[i][j]
            });
            assert_eq!(bit.fold(h..0, ..), 0);
            for _ in 0..500 {
                if h != 0 && w != 0 {
                    let i = rng.rand(h as u64) as usize;
                    let j = rng.rand(w as u64) as usize;
                    let value = rng.rand(2 * B as u64) as i64 - B;
                    if rng.rand(2) == 0 {
                        bit.update(i, j, value);
                        values[i][j] += value;
                    } else {
                        bit.set(i, j, value);
                        values[i][j] = value;
                    }
                }
                let i1 = rng.rand(h as u64 + 1) as usize;
                let i2 = i1 + rng.rand((h - i1) as u64 + 1) as usize;
                let j1 = rng.rand(w as u64 + 1) as usize;
                let j2 = j1 + rng.rand((w - j1) as u64 + 1) as usize;
                assert_eq!(
                    bit.fold(i1..i2, j1..j2),
                    values[i1..i2].iter().flat_map(|row| &row[j1..j2]).sum()
                );
            }
        }
    }

    #[test]
    fn test_update_range_2d() {
        let mut rng = Xorshift::default();
        for h in 0..=40 {
            for w in 0..=40 {
                let mut bit = BinaryIndexedTree2D::<AdditiveOperation<i64>>::new(h, w);
                let mut values = vec![vec![0; w]; h];
                for step in 0..256 {
                    let ((l, r), (b, t)) = if step == 0 {
                        ((0, h), (0, w))
                    } else {
                        rng.random((WithEmptySegment(h), WithEmptySegment(w)))
                    };
                    let v = rng.random(-100..=100);
                    bit.update_range(l..r, b..t, v);
                    for row in &mut values[l..r] {
                        for cell in &mut row[b..t] {
                            *cell += v;
                        }
                    }
                }
                bit.update_range(h..0, .., 1);
                for (i, row) in values.iter().enumerate() {
                    for (j, &v) in row.iter().enumerate() {
                        assert_eq!(bit.accumulate(i, j), v);
                    }
                }
            }
        }
    }
}
