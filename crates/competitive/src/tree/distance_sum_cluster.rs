use super::{Cluster, Zero};
use std::ops::{Add, Mul};

/// Weighted distances under vertex and edge updates.
/// Build with `tree.static_top_tree().dp::<DistanceSumCluster<_>>(weights, lengths)`.
/// Read `fold_all().pairs` for unordered pairs or `fold_path(v).from_end` for vertex `v`.
/// For sums from every vertex under fixed weights use `reroot`.
#[derive(Clone, Copy, Debug)]
pub struct DistanceSumCluster<T> {
    /// Sum of distance times the product of the two vertex weights.
    pub pairs: T,
    /// Sum of distances from the lower path endpoint times the respective vertex weights.
    pub from_end: T,
    from_start: T,
    length: T,
    weight: T,
}

impl<T> Cluster for DistanceSumCluster<T>
where
    T: Copy + Zero + Add<Output = T> + Mul<Output = T>,
{
    type Vertex = T;
    type Edge = T;

    fn vertex(&weight: &T, edge: Option<&T>, _: usize, _: usize) -> Self {
        let length = edge.copied().unwrap_or_else(T::zero);
        Self {
            pairs: T::zero(),
            from_end: T::zero(),
            from_start: length * weight,
            length,
            weight,
        }
    }

    #[inline]
    fn compress(a: &Self, b: &Self) -> Self {
        Self {
            pairs: a.pairs + b.pairs + a.from_end * b.weight + b.from_start * a.weight,
            from_end: a.from_end + b.from_end + b.length * a.weight,
            from_start: a.from_start + b.from_start + a.length * b.weight,
            length: a.length + b.length,
            weight: a.weight + b.weight,
        }
    }

    fn close(mut path: Self) -> Self {
        path.length = T::zero();
        path.from_end = path.from_start;
        path
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        algebra::AdditiveOperation,
        tools::{Xorshift, testutil::for_each_tree},
    };

    #[test]
    fn distance_sums() {
        let mut rng = Xorshift::default();
        for_each_tree(64, |g| {
            let n = g.vertices_size();
            let lengths: Vec<i64> = rng.random_iter(-5..=5).take(n - 1).collect();
            let weights: Vec<i64> = rng.random_iter(-3..=3).take(n).collect();
            let dp = g
                .rooted_tree(rng.random(0..n))
                .static_top_tree()
                .dp::<DistanceSumCluster<_>>(weights.iter().copied(), lengths.iter().copied());
            let mut pairs = 0;
            for u in 0..n {
                let tree = g.rooted_tree(u);
                let depth = tree.weighted_depths::<AdditiveOperation<_>>(|e| lengths[e]);
                let sum = (0..n).map(|v| depth[v] * weights[v]).sum();
                assert_eq!(dp.fold_path(u).from_end, sum);
                pairs += sum * weights[u];
            }
            assert_eq!(dp.fold_all().pairs * 2, pairs);
        });
    }
}
