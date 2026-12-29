use super::{AbelianMonoid, IdempotentMonoid, RangeBoundsExt, advise_huge_pages};
use std::{fmt, ops::RangeBounds};

/// Static grid with O(1) rectangle products. Use `SegmentTree2D` for updates.
pub struct SparseTable2D<M>
where
    M: AbelianMonoid + IdempotentMonoid,
{
    h: usize,
    w: usize,
    stride: usize,
    table: Vec<M::T>,
}

impl<M> Clone for SparseTable2D<M>
where
    M: AbelianMonoid + IdempotentMonoid,
{
    fn clone(&self) -> Self {
        Self {
            h: self.h,
            w: self.w,
            stride: self.stride,
            table: self.table.clone(),
        }
    }
}

impl<M> fmt::Debug for SparseTable2D<M>
where
    M: AbelianMonoid + IdempotentMonoid<T: fmt::Debug>,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SparseTable2D")
            .field("h", &self.h)
            .field("w", &self.w)
            .field("table", &self.table)
            .finish()
    }
}

impl<M> SparseTable2D<M>
where
    M: AbelianMonoid + IdempotentMonoid,
{
    /// Precompute power-of-two rectangles in O(H W log H log W) time and space.
    pub fn from_fn(h: usize, w: usize, mut f: impl FnMut(usize, usize) -> M::T) -> Self {
        let widths = level(w.max(1)) + 1;
        let levels = level(h.max(1)) + 1;
        let stride = offset(w, widths);
        let len = offset(h, levels) * stride;
        let mut table = Vec::with_capacity(len);
        advise_huge_pages(&mut table);
        table.resize(len, M::unit());
        for (i, row) in table[..h * stride].chunks_mut(stride.max(1)).enumerate() {
            for (j, cell) in row[..w].iter_mut().enumerate() {
                *cell = f(i, j);
            }
            let mut prev = 0;
            let mut next = w;
            for b in 1..widths {
                let len = 1 << b;
                let right = prev + len / 2;
                let n = w + 1 - len;
                let (head, tail) = row.split_at_mut(next);
                for ((cell, x), y) in tail[..n]
                    .iter_mut()
                    .zip(&head[prev..prev + n])
                    .zip(&head[right..right + n])
                {
                    *cell = M::operate(x, y);
                }
                prev = next;
                next += n;
            }
        }
        let mut start = 0;
        let mut next = h * stride;
        for a in 1..levels {
            let bottom = start + (1 << (a - 1)) * stride;
            let len = next - bottom;
            let (head, tail) = table.split_at_mut(next);
            for ((cell, x), y) in tail[..len]
                .iter_mut()
                .zip(&head[start..])
                .zip(&head[bottom..])
            {
                *cell = M::operate(x, y);
            }
            start = next;
            next += len;
        }
        Self {
            h,
            w,
            stride,
            table,
        }
    }

    pub fn get(&self, i: usize, j: usize) -> M::T {
        assert!(i < self.h && j < self.w);
        self.table[i * self.stride + j].clone()
    }

    pub fn fold<R0, R1>(&self, rows: R0, cols: R1) -> M::T
    where
        R0: RangeBounds<usize>,
        R1: RangeBounds<usize>,
    {
        let rows = rows.to_range_bounded(0, self.h).expect("invalid range");
        let cols = cols.to_range_bounded(0, self.w).expect("invalid range");
        if rows.is_empty() || cols.is_empty() {
            return M::unit();
        }
        let a = level(rows.len());
        let data = &self.table;
        let top = (offset(self.h, a) + rows.start) * self.stride;
        let bottom = top + (rows.len() - (1 << a)) * self.stride;
        let b = level(cols.len());
        let base = offset(self.w, b);
        let l = base + cols.start;
        let r = base + cols.end - (1 << b);
        M::operate(
            &M::operate(&data[top + l], &data[top + r]),
            &M::operate(&data[bottom + l], &data[bottom + r]),
        )
    }
}

// Two half-length blocks already cover a power-of-two interval.
fn level(n: usize) -> usize {
    ((n - 1) | 1).ilog2() as usize
}

// Each level k stores n + 1 - 2^k valid starting positions.
fn offset(n: usize, levels: usize) -> usize {
    levels * (n + 1) + 1 - (1 << levels)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{algebra::MinOperation, tools::Xorshift};

    #[test]
    fn test_sparse_table_2d() {
        let mut rng = Xorshift::default();
        let grids = (0..=18).flat_map(|h| (0..=18).map(move |w| (h, w)));
        for (h, w) in grids.chain([(1, 70), (70, 1)]) {
            let mut a = vec![vec![0; w]; h];
            let table = SparseTable2D::<MinOperation<i32>>::from_fn(h, w, |i, j| {
                a[i][j] = match (i, j) {
                    (0, 0) => i32::MAX,
                    (0, 1) => i32::MIN,
                    _ => rng.random(-10..=10),
                };
                a[i][j]
            });
            assert_eq!(table.fold(h..0, ..), i32::MAX);
            for (i, row) in a.iter().enumerate() {
                for (j, &v) in row.iter().enumerate() {
                    assert_eq!(table.get(i, j), v);
                    assert_eq!(table.fold(i..=i, j..=j), v);
                }
            }
            for l in 0..=h {
                for r in l..=h {
                    for b in 0..=w {
                        for t in b..=w {
                            let mut min = i32::MAX;
                            for row in &a[l..r] {
                                for &v in &row[b..t] {
                                    min = min.min(v);
                                }
                            }
                            assert_eq!(table.fold(l..r, b..t), min);
                        }
                    }
                }
            }
        }
    }
}
