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
        graph::Graph,
        tools::{Xorshift, testutil::for_each_tree},
    };

    #[test]
    fn distance_sums() {
        let mut rng = Xorshift::default();
        for_each_tree(64, |g| {
            let n = g.vertices_size();
            let tree = g.rooted_tree(rng.random(0..n));
            let mut lengths: Vec<i64> = (1..n).map(|_| rng.random(-5..=5)).collect();
            let mut weights: Vec<i64> = (0..n).map(|_| rng.random(-3..=3)).collect();
            let mut dp = tree
                .static_top_tree()
                .dp::<DistanceSumCluster<_>>(weights.iter().copied(), lengths.iter().copied());
            for i in 0..2 * n {
                if i > n {
                    let e = i - n - 1;
                    lengths[e] = rng.random(-5..=5);
                    dp.set_edge(e, lengths[e]);
                } else if i != 0 {
                    weights[i - 1] = rng.random(-5..=5);
                    dp.set_vertex(i - 1, weights[i - 1]);
                }
                let mut pairs = 0;
                for u in 0..n {
                    let mut stack = vec![(u, n, 0)];
                    let mut sum = 0;
                    while let Some((v, p, d)) = stack.pop() {
                        sum += d * weights[v];
                        if u < v {
                            pairs += d * weights[u] * weights[v];
                        }
                        for a in g.neighbors(v) {
                            if a.to != p {
                                stack.push((a.to, v, d + lengths[a.label]));
                            }
                        }
                    }
                    assert_eq!(dp.fold_path(u).from_end, sum);
                }
                assert_eq!(dp.fold_all().pairs, pairs);
            }
        });
    }
}
