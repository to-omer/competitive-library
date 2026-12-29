use super::{AbelianGroup, RangeBoundsExt};
use std::{fmt, ops::RangeBounds};

/// Batch rectangle updates in O(1). For interleaved queries use
/// `RangeAddBinaryIndexedTree2D`. Differences and intermediate sums must fit in the value type.
pub struct Imos2D<G>
where
    G: AbelianGroup,
{
    h: usize,
    w: usize,
    diff: Vec<G::T>,
}

impl<G> Clone for Imos2D<G>
where
    G: AbelianGroup,
{
    fn clone(&self) -> Self {
        Self {
            h: self.h,
            w: self.w,
            diff: self.diff.clone(),
        }
    }
}

impl<G> fmt::Debug for Imos2D<G>
where
    G: AbelianGroup<T: fmt::Debug>,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Imos2D")
            .field("h", &self.h)
            .field("w", &self.w)
            .field("diff", &self.diff)
            .finish()
    }
}

impl<G> Imos2D<G>
where
    G: AbelianGroup,
{
    pub fn new(h: usize, w: usize) -> Self {
        Self {
            h,
            w,
            diff: vec![G::unit(); h * w],
        }
    }

    pub fn update<R0, R1>(&mut self, rows: R0, cols: R1, value: G::T)
    where
        R0: RangeBounds<usize>,
        R1: RangeBounds<usize>,
    {
        let rows = rows.to_range_bounded(0, self.h).expect("invalid range");
        let cols = cols.to_range_bounded(0, self.w).expect("invalid range");
        if rows.is_empty() || cols.is_empty() {
            return;
        }
        let top = rows.start * self.w;
        let bottom = rows.end * self.w;
        // Column W aliases column zero of the next row. The horizontal
        // prefix continues across that boundary, cancelling the previous row.
        G::operate_assign(&mut self.diff[top + cols.start], &value);
        if let Some(cell) = self.diff.get_mut(top + cols.end) {
            G::rinv_operate_assign(cell, &value);
        }
        if let Some(cell) = self.diff.get_mut(bottom + cols.start) {
            G::rinv_operate_assign(cell, &value);
        }
        if let Some(cell) = self.diff.get_mut(bottom + cols.end) {
            G::operate_assign(cell, &value);
        }
    }

    /// Materialize the grid in O(H W). Cell (i, j) is at index i * W + j.
    pub fn into_vec(mut self) -> Vec<G::T> {
        let mut acc = G::unit();
        let mut prev = None;
        for row in self.diff.chunks_mut(self.w.max(1)) {
            for cell in &mut *row {
                G::operate_assign(&mut acc, cell);
                cell.clone_from(&acc);
            }
            if let Some(above) = prev {
                for (cell, x) in row.iter_mut().zip(above) {
                    G::operate_assign(cell, x);
                }
            }
            prev = Some(&*row);
        }
        self.diff
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        algebra::AdditiveOperation,
        tools::{WithEmptySegment, Xorshift},
    };
    use std::num::Wrapping;

    #[test]
    fn test_imos_2d() {
        let mut rng = Xorshift::default();
        for h in 0..=48 {
            for w in 0..=48 {
                let mut grid = vec![vec![Wrapping(0u8); w]; h];
                let mut imos = Imos2D::<AdditiveOperation<_>>::new(h, w);
                for step in 0..128 {
                    let ((l, r), (b, t), x) = if step == 0 {
                        ((0, h), (0, w), u8::MAX)
                    } else {
                        rng.random((WithEmptySegment(h), WithEmptySegment(w), ..=u8::MAX))
                    };
                    if step == 0 {
                        imos.update(.., .., Wrapping(x));
                    } else {
                        imos.update(l..r, b..t, Wrapping(x));
                    }
                    for row in &mut grid[l..r] {
                        for cell in &mut row[b..t] {
                            *cell += Wrapping(x);
                        }
                    }
                }
                imos.update(h..0, .., Wrapping(1));
                assert!(imos.into_vec().into_iter().eq(grid.into_iter().flatten()));
            }
        }
    }
}
