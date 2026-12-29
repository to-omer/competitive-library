use super::{Bounded, Cluster, RootedTree, StaticTopTreeDp, UndirectedEdgeListGraph, Zero};
use std::{
    iter::{repeat, repeat_n},
    ops::Add,
};

/// Global minimum cut of an undirected graph with mutable edges to an extra vertex.
/// The sum of the star weights must not exceed half of the maximum of `C`.
pub struct DynamicStarMinimumCut<C>
where
    C: Copy + Ord + Bounded + Add<Output = C>,
{
    n: usize,
    cuts: StaticTopTreeDp<CutCluster<C>>,
}

impl<C> DynamicStarMinimumCut<C>
where
    C: Copy + Ord + Bounded + Add<Output = C>,
{
    /// Each star weight connects its vertex to the extra vertex.
    /// `weight` maps edge indices of the fixed graph to weights.
    /// Takes the same graphs as [`UndirectedEdgeListGraph::extreme_set_tree`].
    pub fn new(star: Vec<C>, graph: &UndirectedEdgeListGraph, weight: impl Fn(usize) -> u64) -> Self
    where
        C: Zero + Into<u128> + TryFrom<u128>,
    {
        let n = graph.vertices_size();
        assert_eq!(star.len(), n);
        let (parent, boundary) = graph.extreme_set_tree(weight);
        let root = parent.len();
        let tree = RootedTree::from_indexed_edges(root + 1, root, parent.into_iter().enumerate())
            .static_top_tree();
        // Isolating the extra vertex costs at most this, so larger boundaries never matter.
        let limit = C::maximum().into() / 2;
        let vertices = boundary
            .into_iter()
            .map(|cut| C::try_from(cut.min(limit)).ok().unwrap())
            .zip(star.into_iter().chain(repeat(C::zero())));
        let cuts = tree.dp(vertices, repeat_n((), root));
        Self { n, cuts }
    }

    pub fn minimum_cut(&self) -> C {
        self.cuts.fold_all().off_path
    }

    /// Replaces the weight of the edge from vertex `v` to the extra vertex in O(log n) time.
    pub fn set_weight(&mut self, v: usize, weight: C) {
        assert!(v < self.n);
        self.cuts.apply_vertex(v, |vertex| vertex.1 = weight);
    }
}

struct CutCluster<C> {
    sum: C,
    on_path: C,
    off_path: C,
}

impl<C> Cluster for CutCluster<C>
where
    C: Copy + Ord + Bounded + Add<Output = C>,
{
    type Vertex = (C, C);
    type Edge = ();

    fn vertex(&(cut, sum): &Self::Vertex, _: Option<&()>, _: usize, _: usize) -> Self {
        Self {
            sum,
            on_path: cut + sum,
            off_path: C::maximum(),
        }
    }
    fn compress(upper: &Self, lower: &Self) -> Self {
        // All leaves below the joining edge contribute to every candidate on the upper path.
        Self {
            sum: upper.sum + lower.sum,
            on_path: lower.on_path.min(upper.on_path + lower.sum),
            off_path: upper.off_path.min(lower.off_path),
        }
    }
    fn close(path: Self) -> Self {
        // Further merges can only increase this on-path candidate, so the
        // off-path minimum dominates it even if we leave it in place.
        Self {
            off_path: path.on_path.min(path.off_path),
            ..path
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::{
        Xorshift,
        testutil::{exhaustive_sequences, sequence_cases},
    };

    #[test]
    fn minimum_cut() {
        let mut rng = Xorshift::default();
        let mut updates = Xorshift::default();
        for n in 1..=8 {
            let pairs: Vec<_> = (0..n).flat_map(|u| (0..u).map(move |v| (u, v))).collect();
            let binary = (n <= 5)
                .then(|| exhaustive_sequences([0, 1], pairs.len()..=pairs.len()))
                .into_iter()
                .flatten();
            let weighted = sequence_cases(&mut rng, 0..=u64::MAX, pairs.len()..=pairs.len());
            for weights in binary.chain(weighted) {
                let edges: Vec<_> = pairs
                    .iter()
                    .zip(weights)
                    .flat_map(|(&(u, v), w)| [(u, v, w); 2])
                    .chain([(0, 0, u64::MAX)])
                    .collect();
                let fixed: Vec<u128> = (0usize..1 << n)
                    .map(|side| {
                        edges
                            .iter()
                            .filter(|&&(a, b, _)| ((side >> a) ^ (side >> b)) & 1 != 0)
                            .map(|e| u128::from(e.2))
                            .sum()
                    })
                    .collect();
                let oracle = |star: &[u128]| {
                    let mut sum = vec![0; 1 << n];
                    (1usize..1 << n)
                        .map(|side| {
                            sum[side] =
                                sum[side & (side - 1)] + star[side.trailing_zeros() as usize];
                            fixed[side] + sum[side]
                        })
                        .min()
                        .unwrap()
                };
                let mut star: Vec<u128> = (1..=n as u128).collect();
                let fixed_graph =
                    UndirectedEdgeListGraph::from_edges(n, edges.iter().map(|&(u, v, _)| (u, v)));
                let weight = |i: usize| edges[i].2;
                let mut graph = DynamicStarMinimumCut::new(star.clone(), &fixed_graph, weight);
                assert_eq!(graph.minimum_cut(), oracle(&star));
                let mut small = vec![0; n];
                let mut narrow = DynamicStarMinimumCut::new(vec![0u64; n], &fixed_graph, weight);
                assert_eq!(narrow.minimum_cut(), 0);
                let sweeps = [0, u64::MAX, 1, 0]
                    .into_iter()
                    .flat_map(|w| (0..n).map(move |v| (v, w)));
                let mixed = (0..2 * n).map(|_| (updates.rand(n as u64) as usize, updates.rand64()));
                for (v, w) in sweeps.chain(mixed) {
                    star[v] = u128::from(w);
                    graph.set_weight(v, star[v]);
                    assert_eq!(graph.minimum_cut(), oracle(&star));
                    let w = w / (2 * n as u64);
                    small[v] = u128::from(w);
                    narrow.set_weight(v, w);
                    assert_eq!(u128::from(narrow.minimum_cut()), oracle(&small));
                }
            }
        }
    }
}
