use super::{UndirectedSparseGraph, biconnected_components};

/// The incidence forest of vertices `0..n` and blocks numbered from `n` in the order of
/// [`biconnected_components`].
pub fn block_cut_tree(
    n: usize,
    edges: impl IntoIterator<Item = (usize, usize)>,
) -> UndirectedSparseGraph {
    let blocks = biconnected_components(n, edges);
    let mut incidence = Vec::with_capacity(n + blocks.size());
    for (i, block) in blocks.components().enumerate() {
        incidence.extend(block.iter().map(|&v| (v as usize, n + i)));
    }
    UndirectedSparseGraph::from_edges(n + blocks.size(), incidence)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{graph::Graph, rand, tools::Xorshift};

    #[test]
    fn incidence_forest() {
        let mut rng = Xorshift::default();
        for _ in 0..2000 {
            rand!(rng, n: 1..=40, m: 0..=60, edges: [(0..n, 0..n); m]);
            let tree = block_cut_tree(n, edges.iter().copied());
            let blocks = biconnected_components(n, edges);
            assert_eq!(tree.vertices_size(), n + blocks.size());
            assert_eq!(
                tree.edges_size(),
                blocks.components().map(<[_]>::len).sum::<usize>()
            );
            for (i, block) in blocks.components().enumerate() {
                let mut ids: Vec<_> = tree.neighbors(n + i).map(|a| a.to as u32).collect();
                ids.sort_unstable();
                let mut expected = block.to_vec();
                expected.sort_unstable();
                assert_eq!(ids, expected);
            }
        }
    }
}
