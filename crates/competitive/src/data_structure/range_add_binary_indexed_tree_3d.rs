use super::{AdditiveOperation, ArrayOperation, BinaryIndexedTree3D, RangeBoundsExt, Zero};
use std::ops::{Add, Mul, Neg, RangeBounds, Sub};

/// Box addition and sum in O(log H log W log D). Stores eight coefficients
/// per cell.
/// For range updates and point reads only, use `BinaryIndexedTree3D::update_range`.
/// Indices, signed updates and intermediate products and sums must fit in `T`.
#[derive(Clone, Debug)]
pub struct RangeAddBinaryIndexedTree3D<T>
where
    T: Copy + Zero + Add<Output = T>,
{
    bit: BinaryIndexedTree3D<ArrayOperation<AdditiveOperation<T>, 8>>,
}

impl<T> RangeAddBinaryIndexedTree3D<T>
where
    T: Copy + Zero + Add<Output = T>,
{
    pub fn new(h: usize, w: usize, d: usize) -> Self {
        Self {
            bit: BinaryIndexedTree3D::new(h, w, d),
        }
    }

    /// Builds in O(h w d), visiting the cells in row-major order.
    pub fn from_fn(
        h: usize,
        w: usize,
        d: usize,
        mut f: impl FnMut(usize, usize, usize) -> T,
    ) -> Self {
        Self {
            bit: BinaryIndexedTree3D::from_fn(h, w, d, |i, j, k| {
                // Initial values contribute only to the constant term of a prefix.
                let mut coeffs = [T::zero(); 8];
                coeffs[7] = f(i, j, k);
                coeffs
            }),
        }
    }

    pub fn dimensions(&self) -> [usize; 3] {
        self.bit.dimensions()
    }
}

impl<T> RangeAddBinaryIndexedTree3D<T>
where
    T: Copy + Zero + TryFrom<usize> + Add<Output = T> + Mul<Output = T>,
{
    #[inline]
    pub fn update<R0, R1, R2>(&mut self, x: R0, y: R1, z: R2, value: T)
    where
        R0: RangeBounds<usize>,
        R1: RangeBounds<usize>,
        R2: RangeBounds<usize>,
        T: Neg<Output = T>,
    {
        let [h, w, d] = self.dimensions();
        let x = x.to_range_bounded(0, h).expect("invalid range");
        let y = y.to_range_bounded(0, w).expect("invalid range");
        let z = z.to_range_bounded(0, d).expect("invalid range");
        if x.is_empty() || y.is_empty() || z.is_empty() {
            return;
        }
        for (i, v) in [(x.start, value), (x.end, -value)] {
            for (j, v) in [(y.start, v), (y.end, -v)] {
                for (k, v) in [(z.start, v), (z.end, -v)] {
                    if i == h || j == w || k == d {
                        continue;
                    }
                    let a = -T::try_from(i).ok().unwrap();
                    let b = -T::try_from(j).ok().unwrap();
                    let c = -T::try_from(k).ok().unwrap();
                    // Coefficients of v (x - i) (y - j) (z - k), in subset order.
                    let (va, vb, vab) = (v * a, v * b, v * a * b);
                    let coeffs = [v, va, vb, vab, v * c, va * c, vb * c, vab * c];
                    self.bit.update(i, j, k, coeffs);
                }
            }
        }
    }

    pub fn accumulate0(&self, i: usize, j: usize, k: usize) -> T {
        let [a, b, c, d, e, f, g, h] = self.bit.accumulate0(i, j, k);
        let x = T::try_from(i).ok().unwrap();
        let y = T::try_from(j).ok().unwrap();
        let z = T::try_from(k).ok().unwrap();
        ((a * x + b) * y + (c * x + d)) * z + ((e * x + f) * y + (g * x + h))
    }

    pub fn accumulate(&self, i: usize, j: usize, k: usize) -> T {
        self.accumulate0(i + 1, j + 1, k + 1)
    }

    pub fn fold<R0, R1, R2>(&self, x: R0, y: R1, z: R2) -> T
    where
        R0: RangeBounds<usize>,
        R1: RangeBounds<usize>,
        R2: RangeBounds<usize>,
        T: Sub<Output = T>,
    {
        let [h, w, d] = self.dimensions();
        let x = x.to_range_bounded(0, h).expect("invalid range");
        let y = y.to_range_bounded(0, w).expect("invalid range");
        let z = z.to_range_bounded(0, d).expect("invalid range");
        if x.is_empty() || y.is_empty() || z.is_empty() {
            return T::zero();
        }
        let plane = |i, j| self.accumulate0(i, j, z.end) - self.accumulate0(i, j, z.start);
        plane(x.end, y.end) - plane(x.start, y.end) - plane(x.end, y.start)
            + plane(x.start, y.start)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::{WithEmptySegment, Xorshift};

    #[test]
    fn test_range_add_binary_indexed_tree_3d() {
        let mut rng = Xorshift::default();
        for h in 0..=9 {
            for w in 0..=9 {
                for d in 0..=9 {
                    let mut a = vec![vec![vec![0i64; d]; w]; h];
                    let mut bit = RangeAddBinaryIndexedTree3D::from_fn(h, w, d, |i, j, k| {
                        a[i][j][k] = rng.random(-100..=100);
                        a[i][j][k]
                    });
                    assert_eq!(bit.dimensions(), [h, w, d]);
                    bit.update(h..0, .., .., 1);
                    let ranges = (
                        WithEmptySegment(h),
                        WithEmptySegment(w),
                        WithEmptySegment(d),
                    );
                    for step in 0..128 {
                        let ((l, r), (b, t), (p, q)) = if step == 0 {
                            ((0, h), (0, w), (0, d))
                        } else {
                            rng.random(ranges)
                        };
                        let v = rng.random(-100i64..=100);
                        if step == 0 {
                            bit.update(.., .., .., v);
                        } else {
                            bit.update(l..r, b..t, p..q, v);
                        }
                        for plane in &mut a[l..r] {
                            for row in &mut plane[b..t] {
                                for x in &mut row[p..q] {
                                    *x += v;
                                }
                            }
                        }
                        let ((l, r), (b, t), (p, q)) = rng.random(ranges);
                        let sum = a[l..r]
                            .iter()
                            .flat_map(|plane| &plane[b..t])
                            .flat_map(|row| &row[p..q])
                            .sum();
                        assert_eq!(bit.fold(l..r, b..t, p..q), sum);
                        if l < h && b < w && p < d {
                            assert_eq!(bit.fold(l..=l, b..=b, p..=p), a[l][b][p]);
                        }
                    }
                    if h > 0 && w > 0 && d > 0 {
                        let sum = a.iter().flatten().flatten().sum();
                        assert_eq!(bit.accumulate(h - 1, w - 1, d - 1), sum);
                        assert_eq!(bit.fold(0.., ..=w - 1, ..), sum);
                        assert_eq!(bit.fold(h..0, .., ..), 0);
                        assert_eq!(bit.fold(.., w..0, ..), 0);
                        assert_eq!(bit.fold(.., .., d..0), 0);
                    }
                }
            }
        }
    }
}
