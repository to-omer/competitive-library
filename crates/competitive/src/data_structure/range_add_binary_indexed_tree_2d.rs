use super::{AdditiveOperation, ArrayOperation, BinaryIndexedTree2D, RangeBoundsExt, Zero};
use std::ops::{Add, Mul, Neg, RangeBounds, Sub};

/// Rectangle addition and sum in O(log H log W), with four coefficients per cell.
/// For range updates and point reads only, use `BinaryIndexedTree2D::update_range`.
/// Indices, signed updates and intermediate products and sums must fit in `T`.
#[derive(Clone, Debug)]
pub struct RangeAddBinaryIndexedTree2D<T>
where
    T: Copy + Zero + Add<Output = T>,
{
    bit: BinaryIndexedTree2D<ArrayOperation<AdditiveOperation<T>, 4>>,
}

impl<T> RangeAddBinaryIndexedTree2D<T>
where
    T: Copy + Zero + Add<Output = T>,
{
    pub fn new(h: usize, w: usize) -> Self {
        Self {
            bit: BinaryIndexedTree2D::new(h, w),
        }
    }

    /// Builds in O(h w), visiting the cells in row-major order.
    pub fn from_fn(h: usize, w: usize, mut f: impl FnMut(usize, usize) -> T) -> Self {
        Self {
            bit: BinaryIndexedTree2D::from_fn(h, w, |i, j| {
                // Initial values contribute only to the constant term of a prefix.
                let mut coeffs = [T::zero(); 4];
                coeffs[3] = f(i, j);
                coeffs
            }),
        }
    }

    pub fn dimensions(&self) -> [usize; 2] {
        self.bit.dimensions()
    }
}

impl<T> RangeAddBinaryIndexedTree2D<T>
where
    T: Copy + Zero + TryFrom<usize> + Add<Output = T> + Mul<Output = T>,
{
    pub fn update<R0, R1>(&mut self, rows: R0, cols: R1, value: T)
    where
        R0: RangeBounds<usize>,
        R1: RangeBounds<usize>,
        T: Neg<Output = T>,
    {
        let [h, w] = self.dimensions();
        let rows = rows.to_range_bounded(0, h).expect("invalid range");
        let cols = cols.to_range_bounded(0, w).expect("invalid range");
        if rows.is_empty() || cols.is_empty() {
            return;
        }
        // A corner (i, j) contributes v (x - i) (y - j) to a prefix ending at (x, y).
        for (i, v) in [(rows.start, value), (rows.end, -value)] {
            for (j, v) in [(cols.start, v), (cols.end, -v)] {
                if i == h || j == w {
                    continue;
                }
                let a = T::try_from(i).ok().unwrap();
                let b = T::try_from(j).ok().unwrap();
                self.bit.update(i, j, [v, -v * a, -v * b, v * a * b]);
            }
        }
    }

    pub fn accumulate0(&self, i: usize, j: usize) -> T {
        let [v, a, b, c] = self.bit.accumulate0(i, j);
        let x = T::try_from(i).ok().unwrap();
        let y = T::try_from(j).ok().unwrap();
        (v * x + a) * y + (b * x + c)
    }

    pub fn accumulate(&self, i: usize, j: usize) -> T {
        self.accumulate0(i + 1, j + 1)
    }

    pub fn fold<R0, R1>(&self, rows: R0, cols: R1) -> T
    where
        R0: RangeBounds<usize>,
        R1: RangeBounds<usize>,
        T: Sub<Output = T>,
    {
        let [h, w] = self.dimensions();
        let rows = rows.to_range_bounded(0, h).expect("invalid range");
        let cols = cols.to_range_bounded(0, w).expect("invalid range");
        if rows.is_empty() || cols.is_empty() {
            return T::zero();
        }
        self.accumulate0(rows.end, cols.end)
            - self.accumulate0(rows.start, cols.end)
            - self.accumulate0(rows.end, cols.start)
            + self.accumulate0(rows.start, cols.start)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::{WithEmptySegment, Xorshift};

    #[test]
    fn test_range_add_binary_indexed_tree_2d() {
        let mut rng = Xorshift::default();
        for h in 0..=32 {
            for w in 0..=32 {
                let mut a = vec![vec![0i64; w]; h];
                let mut bit = RangeAddBinaryIndexedTree2D::from_fn(h, w, |i, j| {
                    a[i][j] = rng.random(-100..=100);
                    a[i][j]
                });
                assert_eq!(bit.dimensions(), [h, w]);
                bit.update(h..0, .., 1);
                for step in 0..512 {
                    let ((l, r), (b, t)) = if step == 0 {
                        ((0, h), (0, w))
                    } else {
                        rng.random((WithEmptySegment(h), WithEmptySegment(w)))
                    };
                    let v = rng.random(-100i64..=100);
                    if step == 0 {
                        bit.update(.., .., v);
                    } else {
                        bit.update(l..r, b..t, v);
                    }
                    for row in &mut a[l..r] {
                        for x in &mut row[b..t] {
                            *x += v;
                        }
                    }
                    let (l, r) = rng.random(WithEmptySegment(h));
                    let (b, t) = rng.random(WithEmptySegment(w));
                    let sum = a[l..r].iter().flat_map(|row| &row[b..t]).sum();
                    assert_eq!(bit.fold(l..r, b..t), sum);
                }
                for (i, row) in a.iter().enumerate() {
                    for (j, &v) in row.iter().enumerate() {
                        assert_eq!(bit.fold(i..=i, j..=j), v);
                    }
                }
                if h > 0 && w > 0 {
                    let sum = a.iter().flatten().sum();
                    assert_eq!(bit.accumulate(h - 1, w - 1), sum);
                    assert_eq!(bit.fold(..=h - 1, 0..), sum);
                    assert_eq!(bit.fold(h..0, ..), 0);
                    assert_eq!(bit.fold(.., w..0), 0);
                }
            }
        }
    }
}
