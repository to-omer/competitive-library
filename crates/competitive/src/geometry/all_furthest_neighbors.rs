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
        // The rightmost maxima are monotone and advance by n over a full turn.
        let offset = (1..n).max_by_key(|&k| (ps[0] - ps[k]).norm()).unwrap_or(0);
        let mut indices = smawk(n, n + 1, &|i, j| {
            let j = j + offset;
            let k = if j < n { j } else { j - n };
            (
                i.saturating_sub(j) + j.saturating_sub(i + n),
                Reverse((ps[i] - ps[k]).norm()),
            )
        });
        for i in &mut indices {
            *i += offset;
            if *i >= n {
                *i -= n;
            }
        }
        indices
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        geometry::ConvexHull,
        num::Complex,
        tools::testutil::{grid_subsets, integer_cases},
    };

    #[test]
    fn cyclic_maxima() {
        let hulls = grid_subsets().map(|ps| {
            ConvexHull::from_points(ps.into_iter().map(|p| p.map(|x| x as i32)).collect())
                .into_vec()
        });
        let parabolas =
            integer_cases(0..=80i32).map(|n| (0..n).map(|x| Complex::new(x, x * x)).collect());
        for mut ps in hulls.chain(parabolas) {
            let n = ps.len();
            for _ in 0..n.max(1) {
                let answer = Polygon(&ps).furthest_neighbors();
                assert_eq!(answer.len(), n);
                for (&i, &p) in answer.iter().zip(&ps) {
                    let dist = |q: Complex<i32>| (q.map(i128::from) - p.map(i128::from)).norm();
                    assert_eq!(dist(ps[i]), ps.iter().copied().map(dist).max().unwrap());
                }
                if n > 0 {
                    ps.rotate_left(1);
                }
            }
        }
    }
}
