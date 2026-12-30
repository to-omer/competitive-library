use super::{EdgeListGraph, Monoid};
use std::ops::Add;

/// A nonempty tree stored as child-parent pairs in bottom-up order.
/// `from_indexed_edges`, `RootedTreeScanner`, `EdgeListGraph::rooted_tree` and
/// `SparseGraph::rooted_tree` preserve input positions as edge IDs. These are needed for
/// weighted depths, prefix minimum distance sums, edge lookups, Euler tours, static top trees,
/// centroid decomposition and conversion to a sparse graph.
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

impl<D> EdgeListGraph<D> {
    /// Roots the underlying tree at `root`, ignoring edge directions.
    /// The first endpoint of the first edge is the fastest root.
    pub fn rooted_tree(&self, root: usize) -> RootedTree<u32> {
        let n = self.vertices_size();
        let start = self.edges().next().map_or(root, |&(u, _)| u);
        let mut seen = vec![false; n];
        seen[start] = true;
        let mut order = vec![(0, 0, 0); n - 1];
        for (id, &(u, v)) in self.edges().enumerate() {
            if !(seen[u] | seen[v]) {
                drop(seen);
                let remaining = order.len() - id;
                if id <= n / 2 {
                    drop(order);
                    return RootedTree::from_indexed_edges(n, root, self.edges().copied());
                }
                // Keep the connected prefix as a single root for the remaining
                // forest. Two permanent incidences prevent it from becoming a leaf.
                let mut nodes = vec![(0, 0, 0); n];
                nodes[start].0 = 2;
                for &(child, _, _) in &order[remaining..] {
                    nodes[child as usize].0 = 2;
                }
                // The queue borrows one slot from the completed part.
                let saved = order[remaining];
                let edges = self
                    .edges()
                    .enumerate()
                    .skip(id)
                    .map(|(i, &(u, v))| (u, v, i as u32));
                peel_into(&mut nodes, &mut order[..=remaining], edges, |a, b| a ^ b);
                order[remaining] = saved;
                break;
            }
            let (p, child) = if seen[u] { (u, v) } else { (v, u) };
            seen[u] = true;
            seen[v] = true;
            order[n - 2 - id] = (child as u32, p as u32, id as u32);
        }
        if start != root {
            // Only the path to the old root changes direction. Its edges
            // must follow all off-path children, in reverse order.
            let mut v = root as u32;
            let mut path = Vec::new();
            order.retain(|&(child, parent, id)| {
                if child != v {
                    return true;
                }
                path.push((parent, child, id));
                v = parent;
                false
            });
            order.extend(path.into_iter().rev());
        }
        RootedTree { root, order }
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
    pub fn from_ordered_parents<I>(parents: I) -> Self
    where
        I: IntoIterator<Item = usize, IntoIter: ExactSizeIterator>,
    {
        let parents = parents.into_iter();
        let mut order = vec![(0, 0, ()); parents.len()];
        let mut slots = order.iter_mut().rev();
        parents
            .enumerate()
            .for_each(|(i, p)| *slots.next().unwrap() = ((i + 1) as u32, p as u32, ()));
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

    pub fn subtree_sizes<T>(&self) -> Vec<T>
    where
        T: Copy + From<u8> + Add<Output = T>,
    {
        let mut size = vec![T::from(1); self.vertices_size()];
        for (v, p) in self.bottom_up() {
            size[p] = size[p] + size[v];
        }
        size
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
    if let Some(root) = root {
        nodes[root].0 = 1;
    }
    let mut order = vec![(0, 0, E::default()); n + 1];
    let edges = edges
        .into_iter()
        .enumerate()
        .map(|(i, (u, v))| (u, v, label(i)));
    peel_into(&mut nodes, &mut order, edges, xor);
    // Removing leaves in rounds leaves the root last.
    let root = order[n - 1].0 as usize;
    order.truncate(n - 1);
    RootedTree { root, order }
}

fn peel_into<E>(
    nodes: &mut [(u32, u32, E)],
    order: &mut [(u32, u32, E)],
    edges: impl Iterator<Item = (usize, usize, E)>,
    xor: impl Fn(E, E) -> E,
) where
    E: Copy,
{
    let mut count = 0;
    for (u, v, e) in edges {
        count += 1;
        let a = &mut nodes[u];
        a.0 += 1;
        a.1 ^= v as u32;
        a.2 = xor(a.2, e);
        let b = &mut nodes[v];
        b.0 += 1;
        b.1 ^= u as u32;
        b.2 = xor(b.2, e);
    }
    // One spare slot lets non-leaves overwrite the queue tail without branching.
    let mut tail = 0;
    for (v, &(degree, p, e)) in nodes.iter().enumerate() {
        order[tail] = (v as u32, p, e);
        tail += usize::from(degree <= 1);
    }
    for i in 0..count {
        let (v, p, e) = order[i];
        let a = &mut nodes[p as usize];
        a.0 -= 1;
        a.1 ^= v;
        a.2 = xor(a.2, e);
        order[tail] = (p, a.1, a.2);
        tail += usize::from(a.0 == 1);
    }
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
        assert_eq!(tree.subtree_sizes::<usize>(), size);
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

    #[test]
    fn rooted_tree_from_disconnected_prefix() {
        for n in 4..=32 {
            // The first `i` edges are connected and the next one is not.
            for i in 1..n - 2 {
                let mut edges: Vec<_> = (1..n)
                    .map(|v| if v % 2 == 0 { (v, v - 1) } else { (v - 1, v) })
                    .collect();
                edges.swap(i, n - 2);
                let graph = UndirectedEdgeListGraph::from_edges(n, edges);
                for root in 0..n {
                    let tree = graph.rooted_tree(root);
                    for (v, p, id) in tree.bottom_up_edges() {
                        let expected = if v < root { v + 1 } else { v - 1 };
                        assert_eq!(p, expected);
                        let (a, b) = graph.edges().as_slice()[id];
                        assert_eq!((a.min(b), a.max(b)), (v.min(p), v.max(p)));
                    }
                    let size: Vec<usize> = tree.subtree_sizes();
                    assert_eq!(size[root], n);
                }
            }
        }
    }
}
