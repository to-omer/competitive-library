use super::{Polygon, smawk};
use std::{
    cmp::Reverse,
    ops::{Add, Mul, Sub},
};

impl<T> Polygon<'_, T> {
    /// Furthest vertex indices for a strictly convex polygon in cyclic order.
    pub fn furthest_neighbors(&self) -> Vec<usize>
    where
        T: Copy + Ord + Sub<Output = T> + Add<Output = T> + Mul<Output = T>,
    {
        let ps = self.0;
        let n = ps.len();
        // Pad each cyclic row with increasing penalties outside its valid interval.
        let mut indices = smawk(n, 2 * n, &|i, j| {
            let k = if j < n { j } else { j - n };
            (
                i.saturating_sub(j) + j.saturating_sub(i + n),
                Reverse((ps[i] - ps[k]).norm()),
            )
        });
        for i in &mut indices {
            if *i >= n {
                *i -= n;
            }
        }
        indices
    }
}
