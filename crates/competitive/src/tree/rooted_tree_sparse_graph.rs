use super::{RootedTree, SparseGraph, SparseGraphConstruction};

impl<D> SparseGraph<D> {
    /// Ignores edge directions and preserves edge IDs.
    pub fn rooted_tree(&self, root: usize) -> RootedTree<u32> {
        RootedTree::from_indexed_edges(self.vertices_size(), root, self.edges.iter().copied())
    }
}

impl RootedTree<u32> {
    /// Preserves edge IDs and orients each edge from parent to child.
    /// Use DirectedEdge for children with edge IDs, UndirectedEdge for all neighbors.
    /// If a DFS preorder is already available, its children need only one more array.
    pub fn sparse_graph<D>(&self) -> SparseGraph<D>
    where
        D: SparseGraphConstruction,
    {
        let mut edges = vec![(0, 0); self.edges_size()];
        for (v, p, e) in self.bottom_up_edges() {
            edges[e] = (p, v);
        }
        SparseGraph::from_edges(self.vertices_size(), edges)
    }
}
