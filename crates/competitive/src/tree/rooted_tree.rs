use super::{EdgeListGraph, Monoid};
use std::ops::Range;

/// A nonempty tree stored as child-parent pairs in bottom-up order.
/// `from_indexed_edges`, `RootedTreeScanner`, `EdgeListGraph::rooted_tree` and
/// `SparseGraph::rooted_tree` preserve input positions as edge IDs. These are needed for
/// weighted depths, edge lookups, Euler tours, static top trees, centroid decomposition
/// and conversion to a sparse graph.
/// Sibling order in `bottom_up` and Euler tours is unspecified.
#[derive(Clone, Debug)]
pub struct RootedTree<E = ()> {
    root: usize,
    order: Vec<(u32, u32, E)>,
}

/// The edge argument for tree operations is either an input index or `()`.
pub trait TreeEdge: Copy {
    type Id: Copy;
    fn id(self) -> Self::Id;
}

impl TreeEdge for () {
    type Id = ();
    fn id(self) {}
}

impl TreeEdge for u32 {
    type Id = usize;
    fn id(self) -> usize {
        self as usize
    }
}

/// Use for subtree ranges alone, EulerTour for entry/exit events and HeavyLightDecomposition for path ranges.
#[derive(Clone, Debug)]
pub struct DfsPreorder {
    index: Vec<u32>,
    end: Vec<u32>,
    order: Vec<usize>,
}

impl<D> EdgeListGraph<D> {
    /// Roots the underlying tree at `root`, ignoring edge directions.
    pub fn rooted_tree(&self, root: usize) -> RootedTree<u32> {
        RootedTree::from_indexed_edges(self.vertices_size(), root, self.edges().copied())
    }
}

impl RootedTree {
    pub fn from_edges(
        n: usize,
        root: usize,
        edges: impl IntoIterator<Item = (usize, usize)>,
    ) -> Self {
        peel(n, Some(root), edges, |_| (), |_, _| ())
    }

    /// Roots at one of the centers of the unweighted tree, ignoring edge directions.
    pub fn from_edges_at_center(n: usize, edges: impl IntoIterator<Item = (usize, usize)>) -> Self {
        peel(n, None, edges, |_| (), |_, _| ())
    }

    pub fn from_indexed_edges(
        n: usize,
        root: usize,
        edges: impl IntoIterator<Item = (usize, usize)>,
    ) -> RootedTree<u32> {
        peel(n, Some(root), edges, |i| i as u32, |a, b| a ^ b)
    }

    /// One parent per vertex, with `usize::MAX` at the root.
    pub fn from_parents(parents: &[usize]) -> Self {
        let root = parents.iter().position(|&p| p == !0).unwrap();
        let edges = parents
            .iter()
            .copied()
            .enumerate()
            .filter(|&(_, p)| p != !0);
        Self::from_edges(parents.len(), root, edges)
    }

    /// Parents of vertices 1 through n-1, each smaller than its child.
    pub fn from_ordered_parents(parents: impl IntoIterator<Item = usize>) -> Self {
        let mut order: Vec<_> = parents
            .into_iter()
            .enumerate()
            .map(|(i, p)| ((i + 1) as u32, p as u32, ()))
            .collect();
        order.reverse();
        Self { root: 0, order }
    }
}

impl<E> RootedTree<E> {
    pub fn root(&self) -> usize {
        self.root
    }

    pub fn vertices_size(&self) -> usize {
        self.order.len() + 1
    }

    pub fn edges_size(&self) -> usize {
        self.order.len()
    }

    /// Yields (child, parent). Reverse the iterator for a top-down traversal.
    #[inline]
    pub fn bottom_up(
        &self,
    ) -> impl DoubleEndedIterator<Item = (usize, usize)> + ExactSizeIterator + '_ {
        self.order.iter().map(|&(v, p, _)| (v as usize, p as usize))
    }

    /// Parent of each vertex, with `usize::MAX` at the root.
    pub fn parents(&self) -> Vec<usize> {
        let mut parent = vec![!0; self.vertices_size()];
        for (v, p) in self.bottom_up() {
            parent[v] = p;
        }
        parent
    }

    pub fn depths(&self) -> Vec<usize> {
        let mut depth = vec![0; self.vertices_size()];
        for (v, p) in self.bottom_up().rev() {
            depth[v] = depth[p] + 1;
        }
        depth
    }

    pub fn subtree_sizes(&self) -> Vec<usize> {
        self.sizes()
    }

    pub fn centroid(&self) -> usize {
        let n = self.vertices_size();
        let mut size = vec![1usize; n];
        for (v, p) in self.bottom_up() {
            if size[v] * 2 >= n {
                return v;
            }
            size[p] += size[v];
        }
        self.root
    }

    pub fn dfs_preorder(&self) -> DfsPreorder {
        let n = self.vertices_size();
        let mut index: Vec<u32> = self.sizes();
        let mut end = vec![0; n];
        end[self.root] = n as u32;
        // Children take space from the right. The remaining slot belongs to the parent.
        for (v, p) in self.bottom_up().rev() {
            let r = index[p];
            index[p] -= index[v];
            index[v] = r;
            end[v] = r;
        }
        let mut order = vec![0; n];
        for (v, i) in index.iter_mut().enumerate() {
            *i -= 1;
            order[*i as usize] = v;
        }
        DfsPreorder { index, end, order }
    }
}

impl<E> RootedTree<E>
where
    E: TreeEdge,
{
    /// Yields (child, parent, edge label). Labels are input edge IDs or `()`.
    #[inline]
    pub fn bottom_up_edges(
        &self,
    ) -> impl DoubleEndedIterator<Item = (usize, usize, E::Id)> + ExactSizeIterator + '_ {
        self.order
            .iter()
            .map(|&(v, p, e)| (v as usize, p as usize, e.id()))
    }
}

impl RootedTree<u32> {
    /// Folds the edge weights on every root-to-vertex path in that order.
    pub fn weighted_depths<M>(&self, weight: impl Fn(usize) -> M::T) -> Vec<M::T>
    where
        M: Monoid,
    {
        let mut depth = vec![M::unit(); self.vertices_size()];
        for (v, p, e) in self.bottom_up_edges().rev() {
            depth[v] = M::operate(&depth[p], &weight(e));
        }
        depth
    }

    /// Incoming edge ID of each vertex, with `usize::MAX` at the root.
    pub fn parent_edges(&self) -> Vec<usize> {
        let mut edge = vec![!0; self.vertices_size()];
        for (v, _, e) in self.bottom_up_edges() {
            edge[v] = e;
        }
        edge
    }

    pub fn edge_children(&self) -> Vec<usize> {
        let mut child = vec![0; self.edges_size()];
        for (v, _, e) in self.bottom_up_edges() {
            child[e] = v;
        }
        child
    }
}

impl<E> RootedTree<E> {
    pub(super) fn sizes<T>(&self) -> Vec<T>
    where
        T: Copy + From<u8> + std::ops::Add<Output = T>,
    {
        let mut size = vec![T::from(1); self.vertices_size()];
        for (v, p) in self.bottom_up() {
            size[p] = size[p] + size[v];
        }
        size
    }
}

impl DfsPreorder {
    pub fn dfs_order(&self) -> &[usize] {
        &self.order
    }

    pub fn dfs_index(&self, v: usize) -> usize {
        self.index[v] as usize
    }

    pub fn subtree_range(&self, v: usize) -> Range<usize> {
        self.dfs_index(v)..self.end[v] as usize
    }

    pub fn subtree_size(&self, v: usize) -> usize {
        self.subtree_range(v).len()
    }

    /// Uses the existing preorder without extra memory. For edge IDs, build
    /// a directed `sparse_graph` from the tree and iterate over its neighbors.
    pub fn children(&self, v: usize) -> impl Iterator<Item = usize> + '_ {
        let mut i = self.dfs_index(v) + 1;
        std::iter::from_fn(move || {
            if i == self.end[v] as usize {
                return None;
            }
            let child = self.order[i];
            i = self.end[child] as usize;
            Some(child)
        })
    }
}

fn peel<E>(
    n: usize,
    root: Option<usize>,
    edges: impl IntoIterator<Item = (usize, usize)>,
    label: impl Fn(usize) -> E,
    xor: impl Fn(E, E) -> E,
) -> RootedTree<E>
where
    E: Copy + Default,
{
    let mut nodes = vec![(0u32, 0u32, E::default()); n];
    for (i, (u, v)) in edges.into_iter().enumerate() {
        let e = label(i);
        let a = &mut nodes[u];
        a.0 += 1;
        a.1 ^= v as u32;
        a.2 = xor(a.2, e);
        let b = &mut nodes[v];
        b.0 += 1;
        b.1 ^= u as u32;
        b.2 = xor(b.2, e);
    }
    if let Some(root) = root {
        nodes[root].0 += 1;
    }
    // Removing leaves in rounds leaves the root last. One spare slot lets
    // non-leaves overwrite the current tail without branching.
    let mut order = vec![(0, 0, E::default()); n + 1];
    let mut tail = 0;
    for (v, &(degree, p, e)) in nodes.iter().enumerate() {
        order[tail] = (v as u32, p, e);
        tail += usize::from(degree <= 1);
    }
    for i in 0..n - 1 {
        let (v, p, e) = order[i];
        let a = &mut nodes[p as usize];
        a.0 -= 1;
        a.1 ^= v;
        a.2 = xor(a.2, e);
        order[tail] = (p, a.1, a.2);
        tail += usize::from(a.0 == 1);
    }
    let root = order[n - 1].0 as usize;
    order.truncate(n - 1);
    RootedTree { root, order }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        algebra::ConcatenateOperation,
        graph::{
            DirectedEdge, DirectedSparseGraph, Graph, UndirectedEdge, UndirectedEdgeListGraph,
        },
        scan,
        tools::{Scan, ScanSource, Scanner, Xorshift, testutil::for_each_tree},
        tree::RootedTreeScanner,
    };
    use std::fmt::Write;

    struct NonCloneWeight(usize);

    impl Scan for NonCloneWeight {
        type Output = Self;

        fn scan<I: ScanSource>(iter: &mut I) -> Option<Self> {
            usize::scan(iter).map(Self)
        }
    }

    fn check_tree<E>(
        tree: &RootedTree<E>,
        queue: &[usize],
        parent: &[usize],
        depth: &[usize],
        size: &[usize],
        children: &[Vec<usize>],
    ) {
        let n = parent.len();
        let root = queue[0];
        assert_eq!(tree.root(), root);
        assert_eq!(tree.parents(), parent);
        assert_eq!(tree.depths(), depth);
        assert_eq!(tree.subtree_sizes(), size);
        let mut seen = vec![false; n];
        for (v, p) in tree.bottom_up() {
            assert_eq!(p, parent[v]);
            assert!(!seen[v] && !seen[p]);
            seen[v] = true;
        }
        assert!(seen.iter().enumerate().all(|(v, &b)| b == (v != root)));
        let c = tree.centroid();
        assert!((n - size[c]) * 2 <= n);
        assert!(children[c].iter().all(|&v| size[v] * 2 <= n));

        let dfs = tree.dfs_preorder();
        let mut end = vec![0; n];
        for (v, right) in end.iter_mut().enumerate() {
            let i = dfs.dfs_index(v);
            assert_eq!(dfs.dfs_order()[i], v);
            *right = i + 1;
        }
        for &v in queue.iter().rev() {
            let i = dfs.dfs_index(v);
            assert_eq!(end[v] - i, size[v]);
            assert_eq!(dfs.subtree_range(v), i..end[v]);
            assert_eq!(dfs.subtree_size(v), size[v]);
            let mut actual: Vec<_> = dfs.children(v).collect();
            actual.sort_unstable();
            assert_eq!(actual, children[v]);
            if v != root {
                let p = parent[v];
                assert!(dfs.dfs_index(p) < i);
                end[p] = end[p].max(end[v]);
            }
        }
    }

    #[test]
    fn rooted_tree() {
        for_each_tree(200, |graph| {
            let n = graph.vertices_size();
            let edges = UndirectedEdgeListGraph::from_edges(n, graph.edges.iter().copied());
            let reversed = DirectedSparseGraph::from_edges(
                n,
                graph.edges.iter().map(|&(u, v)| (v, u)).collect(),
            );
            let center = RootedTree::from_edges_at_center(n, graph.edges.iter().copied());
            let mut roots = vec![0, n / 2, n - 1, center.root()];
            roots.sort_unstable();
            roots.dedup();
            for root in roots {
                let mut parent = vec![!0; n];
                let mut parent_edge = vec![!0; n];
                let mut edge_child = vec![0; n - 1];
                let mut depth = vec![0; n];
                let mut queue = vec![root];
                let mut children = vec![Vec::new(); n];
                for i in 0..n {
                    let p = queue[i];
                    for a in graph.neighbors(p) {
                        if a.to != parent[p] {
                            parent[a.to] = p;
                            parent_edge[a.to] = a.label;
                            edge_child[a.label] = a.to;
                            depth[a.to] = depth[p] + 1;
                            queue.push(a.to);
                            children[p].push(a.to);
                        }
                    }
                    children[p].sort_unstable();
                }
                let mut size = vec![1; n];
                for &v in queue[1..].iter().rev() {
                    size[parent[v]] += size[v];
                }
                for tree in [
                    RootedTree::from_edges(n, root, edges.edges().copied()),
                    RootedTree::from_parents(&parent),
                ] {
                    check_tree(&tree, &queue, &parent, &depth, &size, &children);
                }
                if root == center.root() {
                    check_tree(&center, &queue, &parent, &depth, &size, &children);
                }
                if root == 0 && (1..n).all(|v| parent[v] < v) {
                    let ordered = RootedTree::from_ordered_parents(parent[1..].iter().copied());
                    check_tree(&ordered, &queue, &parent, &depth, &size, &children);
                }
                if root == n - 1 {
                    let mut input = String::new();
                    for (i, &(u, v)) in graph.edges.iter().enumerate() {
                        writeln!(input, "{u} {v} {i}").unwrap();
                    }
                    input.push_str("42");
                    let mut scanner = Scanner::new(&input);
                    scan!(scanner, (tree, values): @RootedTreeScanner::<usize, NonCloneWeight>::new(n, root), next: usize);
                    assert_eq!(tree.root(), root);
                    assert_eq!(tree.parent_edges(), parent_edge);
                    assert!(values.iter().map(|x| x.0).eq(0..n - 1));
                    assert_eq!(next, 42);
                }
                let indexed = graph.rooted_tree(root);
                let directed = indexed.sparse_graph::<DirectedEdge>();
                let undirected = indexed.sparse_graph::<UndirectedEdge>();
                for (e, &v) in edge_child.iter().enumerate() {
                    assert_eq!(directed.edges[e], (parent[v], v));
                    assert_eq!(undirected.edges[e], (parent[v], v));
                }
                for (v, expected) in children.iter().enumerate() {
                    let mut actual: Vec<_> = directed.neighbors(v).map(|a| a.to).collect();
                    actual.sort_unstable();
                    assert_eq!(&actual, expected);
                }
                for tree in [
                    indexed,
                    edges.rooted_tree(root),
                    directed.rooted_tree(root),
                    undirected.rooted_tree(root),
                    reversed.rooted_tree(root),
                ] {
                    check_tree(&tree, &queue, &parent, &depth, &size, &children);
                    assert_eq!(tree.parent_edges(), parent_edge);
                    assert_eq!(tree.edge_children(), edge_child);
                    for (v, p, e) in tree.bottom_up_edges() {
                        assert_eq!((p, e), (parent[v], parent_edge[v]));
                    }
                }
            }
        });
    }

    #[test]
    fn weighted_depths() {
        let mut rng = Xorshift::default();
        for_each_tree(256, |g| {
            let n = g.vertices_size();
            let root = rng.random(0..n);
            let tree = g.rooted_tree(root);
            let paths = tree.weighted_depths::<ConcatenateOperation<_>>(|e| vec![e]);
            let mut stack = vec![(root, !0, Vec::new())];
            while let Some((v, p, path)) = stack.pop() {
                assert_eq!(paths[v], path);
                for a in g.neighbors(v) {
                    if a.to != p {
                        let mut next = path.clone();
                        next.push(a.label);
                        stack.push((a.to, v, next));
                    }
                }
            }
        });
    }
}
