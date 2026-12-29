use super::{MarkedScan, RootedTree, Scan, ScanSource, UndirectedEdgeListGraphScanner};

/// Reads `n - 1` lines of `u v value` with zero-based edge IDs in input order.
/// Returns the rooted tree and the values in that order. Use `()` for unweighted edges.
pub struct RootedTreeScanner<U, T = ()> {
    edges: UndirectedEdgeListGraphScanner<U, T>,
    root: usize,
}

impl<U, T> RootedTreeScanner<U, T> {
    pub fn new(n: usize, root: usize) -> Self {
        Self {
            edges: UndirectedEdgeListGraphScanner::new(n, n - 1),
            root,
        }
    }
}

impl<U, T> MarkedScan for RootedTreeScanner<U, T>
where
    U: Scan<Output = usize>,
    T: Scan,
{
    type Output = (RootedTree<u32>, Vec<T::Output>);

    fn mscan<I: ScanSource>(self, iter: &mut I) -> Option<Self::Output> {
        let (graph, values) = self.edges.mscan(iter)?;
        Some((graph.rooted_tree(self.root), values))
    }
}
