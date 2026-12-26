use super::{Cluster, StaticTopTree, StaticTopTreeDp, extreme_set_tree};

/// Global minimum cut of an undirected graph with mutable edges to an extra vertex.
pub struct DynamicStarMinimumCut {
    n: usize,
    cuts: StaticTopTreeDp<CutCluster>,
}

impl DynamicStarMinimumCut {
    /// Each star weight connects its vertex to the extra vertex.
    /// Takes the same fixed graphs as [`extreme_set_tree`].
    pub fn new(star: Vec<u64>, edges: impl IntoIterator<Item = (usize, usize, u64)>) -> Self {
        let n = star.len();
        let (parent, boundary) = extreme_set_tree(n, edges);
        let root = parent.len();
        let tree = StaticTopTree::from_edges(root + 1, root, parent.into_iter().enumerate());
        let vertices = boundary
            .into_iter()
            .zip(star.into_iter().chain(std::iter::repeat(0)));
        let cuts = tree.dp(vertices, std::iter::repeat_n((), root));
        Self { n, cuts }
    }

    pub fn minimum_cut(&self) -> u128 {
        self.cuts.fold_all().off_path
    }

    /// Replaces the weight of the edge from vertex `v` to the extra vertex in O(log n) time.
    pub fn set_weight(&mut self, v: usize, weight: u64) {
        assert!(v < self.n);
        self.cuts.apply_vertex(v, |vertex| vertex.1 = weight);
    }
}

struct CutCluster {
    sum: u128,
    on_path: u128,
    off_path: u128,
}

impl Cluster for CutCluster {
    type Vertex = (u128, u64);
    type Edge = ();

    fn vertex(&(cut, star): &Self::Vertex, _: Option<&()>, _: usize, _: usize) -> Self {
        let sum = u128::from(star);
        Self {
            sum,
            on_path: cut.saturating_add(sum),
            off_path: u128::MAX,
        }
    }
    fn compress(upper: &Self, lower: &Self) -> Self {
        // All leaves below the joining edge contribute to every candidate on the upper path.
        Self {
            sum: upper.sum + lower.sum,
            on_path: lower.on_path.min(upper.on_path.saturating_add(lower.sum)),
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
                let oracle = |star: &[u64]| {
                    (1usize..1 << n)
                        .map(|side| {
                            fixed[side]
                                + star
                                    .iter()
                                    .enumerate()
                                    .filter(|&(i, _)| side >> i & 1 != 0)
                                    .map(|(_, &w)| u128::from(w))
                                    .sum::<u128>()
                        })
                        .min()
                        .unwrap()
                };
                let mut star: Vec<u64> = (1..=n as u64).collect();
                let mut graph = DynamicStarMinimumCut::new(star.clone(), edges.iter().copied());
                assert_eq!(graph.minimum_cut(), oracle(&star));
                let sweeps = [0, u64::MAX, 1, 0]
                    .into_iter()
                    .flat_map(|w| (0..n).map(move |v| (v, w)));
                let mixed = (0..2 * n).map(|_| (updates.rand(n as u64) as usize, updates.rand64()));
                for (v, w) in sweeps.chain(mixed) {
                    star[v] = w;
                    graph.set_weight(v, w);
                    assert_eq!(graph.minimum_cut(), oracle(&star));
                }
            }
        }
    }
}
