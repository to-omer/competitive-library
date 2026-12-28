use super::{DirectedSparseGraph, StronglyConnectedComponent};

impl StronglyConnectedComponent {
    /// Builds the condensation graph from the original directed edges.
    pub fn gen_cgraph(
        &self,
        edges: impl IntoIterator<Item = (usize, usize)>,
    ) -> DirectedSparseGraph {
        let ids = self.component_ids();
        let n = self.size();
        let mut heads = vec![u32::MAX; n];
        let mut arcs = Vec::new();
        for (u, v) in edges {
            let (u, v) = (ids[u], ids[v]);
            if u != v {
                let prev = std::mem::replace(&mut heads[u], arcs.len() as u32);
                arcs.push((v as u32, prev));
            }
        }
        let mut seen = vec![usize::MAX; n];
        let mut edges = Vec::new();
        for (u, mut i) in heads.into_iter().enumerate() {
            while i != u32::MAX {
                let (v, prev) = arcs[i as usize];
                let v = v as usize;
                if seen[v] != u {
                    seen[v] = u;
                    edges.push((u, v));
                }
                i = prev;
            }
        }
        DirectedSparseGraph::from_edges(n, edges)
    }
}
