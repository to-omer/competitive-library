use super::XorLinkedRootedTree;

/// Centroid decomposition with relaxed balance. A component at depth `d` has fewer
/// than `2n / 2^d` vertices, but its split vertex need not be a centroid.
#[derive(Clone, Debug)]
pub struct CentroidDecomposition {
    index: Vec<u32>,
    nodes: Vec<Node>,
}

pub struct CentroidBranch<'a> {
    nodes: &'a [Node],
    center: usize,
    first: usize,
}

#[derive(Clone, Copy, Debug)]
struct Node {
    vertex: u32,
    edge: u32,
    depth: u32,
    end: u32,
    up: u32,
    priority: u32,
    split_parent: u32,
}

impl CentroidDecomposition {
    /// Splits each component at the unique maximum of the XOR of the subtree
    /// sizes of a vertex and its children in the tree rooted at vertex 0.
    /// Construction takes O(n) time and space. The decomposition has at most
    /// floor(log2(n)) + 1 levels.
    pub fn from_edges(n: usize, edges: impl IntoIterator<Item = (usize, usize)>) -> Self {
        let mut order = Vec::with_capacity(n - 1);
        let mut size = vec![1; n];
        XorLinkedRootedTree::builder(n)
            .with_eindexed()
            .run(0, edges, |v, p, e| {
                order.push((v as u32, p as u32, e as u32));
                size[p] += size[v];
            });
        let mut index = vec![0; n];
        let mut nodes = vec![
            Node {
                vertex: 0,
                edge: u32::MAX,
                depth: 0,
                end: n as u32,
                up: u32::MAX,
                priority: n as u32,
                split_parent: u32::MAX,
            };
            n
        ];
        // Allocate preorder intervals from right to left. Once a vertex is
        // placed, its size slot becomes the end of the space left for children.
        for &(v, p, e) in order.iter().rev() {
            let (v, p) = (v as usize, p as usize);
            let up = index[p];
            let end = size[p];
            let len = size[v];
            let start = end - len;
            size[p] = start;
            size[v] = end;
            index[v] = start;
            let parent = &mut nodes[up as usize];
            parent.priority ^= len;
            let depth = parent.depth + 1;
            nodes[start as usize] = Node {
                vertex: v as u32,
                edge: e,
                depth,
                end,
                up,
                priority: len,
                split_parent: u32::MAX,
            };
        }
        // Merge the two exposed ancestor chains in increasing priority order.
        for i in (1..n).rev() {
            let (mut x, mut y) = (i as u32, nodes[i].up);
            if nodes[x as usize].priority > nodes[y as usize].priority {
                std::mem::swap(&mut x, &mut y);
            }
            loop {
                let next = nodes[x as usize].split_parent;
                if next == u32::MAX {
                    nodes[x as usize].split_parent = y;
                    break;
                }
                if nodes[next as usize].priority > nodes[y as usize].priority {
                    nodes[x as usize].split_parent = y;
                    x = y;
                    y = next;
                } else {
                    x = next;
                }
            }
        }
        Self { index, nodes }
    }

    /// Returns the parent in the decomposition, or `None` at its root.
    pub fn parent(&self, v: usize) -> Option<usize> {
        let p = self.nodes[self.index[v] as usize].split_parent;
        self.nodes.get(p as usize).map(|x| x.vertex as usize)
    }

    /// Yields the nonempty branches left by removing `v` from the component it splits.
    pub fn branches(&self, v: usize) -> impl Iterator<Item = CentroidBranch<'_>> {
        let center = self.index[v] as usize;
        let nodes = &self.nodes;
        let root = &nodes[center];
        let end = root.end as usize;
        let children = std::iter::successors((center + 1 < end).then_some(center + 1), move |&i| {
            let next = nodes[i].end as usize;
            (next < end).then_some(next)
        });
        children
            .chain((root.up != u32::MAX).then_some(root.up as usize))
            .filter(move |&i| nodes[i].priority < root.priority)
            .map(move |first| CentroidBranch {
                nodes,
                center,
                first,
            })
    }
}

impl CentroidBranch<'_> {
    /// Visits the branch in DFS preorder away from the split vertex.
    /// `visit(parent, vertex, edge, depth)` receives original vertex and edge indices
    /// and the distance in edges from the split vertex. Return false to skip descendants.
    pub fn traverse(&self, mut visit: impl FnMut(usize, usize, usize, usize) -> bool) {
        let nodes = self.nodes;
        let root = &nodes[self.center];
        if self.first > self.center {
            self.descend(
                self.first..nodes[self.first].end as usize,
                root,
                0,
                &mut visit,
            );
            return;
        }
        // On the way up, the other children occupy two intervals on either
        // side of the subtree we entered from.
        let mut child = self.center;
        let mut d = 1;
        while let Some(p) = nodes.get(nodes[child].up as usize) {
            let u = &nodes[child];
            if p.priority >= root.priority
                || !visit(u.vertex as usize, p.vertex as usize, u.edge as usize, d)
            {
                break;
            }
            self.descend(u.up as usize + 1..child, p, d, &mut visit);
            self.descend(u.end as usize..p.end as usize, p, d, &mut visit);
            child = u.up as usize;
            d += 1;
        }
    }

    fn descend(
        &self,
        range: std::ops::Range<usize>,
        ancestor: &Node,
        distance: usize,
        visit: &mut impl FnMut(usize, usize, usize, usize) -> bool,
    ) {
        let mut i = range.start;
        let priority = self.nodes[self.center].priority;
        while i < range.end {
            let node = &self.nodes[i];
            let d = distance + (node.depth - ancestor.depth) as usize;
            if node.priority < priority
                && visit(
                    self.nodes[node.up as usize].vertex as usize,
                    node.vertex as usize,
                    node.edge as usize,
                    d,
                )
            {
                i += 1;
            } else {
                i = node.end as usize;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::CentroidDecomposition;
    use crate::{
        graph::{Graph, UndirectedSparseGraph},
        tools::{Xorshift, testutil::exhaustive_sequences},
        tree::{MixedTree, PathTree, StarTree},
    };

    fn priorities(graph: &UndirectedSparseGraph) -> Vec<u64> {
        let sizes = graph.tree_size(0);
        let mut priority = sizes.clone();
        for &(x, y) in &graph.edges {
            let (u, v) = if sizes[x] > sizes[y] { (x, y) } else { (y, x) };
            priority[u] ^= sizes[v];
        }
        priority
    }

    fn for_each_tree(max_n: usize, mut check: impl FnMut(&UndirectedSparseGraph)) {
        for n in 1..=6 {
            for parents in exhaustive_sequences(0..n, n - 1..=n - 1) {
                if parents.iter().enumerate().all(|(i, &p)| p <= i) {
                    let edges = parents.into_iter().enumerate().map(|(i, p)| (p, i + 1));
                    let graph = UndirectedSparseGraph::from_edges(n, edges.collect());
                    check(&graph);
                }
            }
        }
        let mut rng = Xorshift::default();
        for n in 7..=max_n {
            for graph in [
                rng.random(PathTree(n)),
                rng.random(StarTree(n)),
                rng.random(MixedTree(n)),
            ] {
                check(&graph);
            }
        }
    }

    #[test]
    fn test_centroid_decomposition() {
        for_each_tree(1200, |graph| {
            let n = graph.vertices_size();
            let result = CentroidDecomposition::from_edges(n, graph.edges.iter().copied());
            let priority = priorities(graph);
            let mut removed = vec![false; n];
            let mut pending = vec![(0, None, 0)];
            while let Some((start, parent, depth)) = pending.pop() {
                let mut component = vec![(start, n)];
                let mut i = 0;
                while i < component.len() {
                    let (v, p) = component[i];
                    for a in graph.neighbors(v) {
                        if a.to != p && !removed[a.to] {
                            component.push((a.to, v));
                        }
                    }
                    i += 1;
                }
                let &(v, _) = component.iter().max_by_key(|&&(v, _)| priority[v]).unwrap();
                assert!(
                    component
                        .iter()
                        .all(|&(u, _)| u == v || priority[u] < priority[v])
                );
                assert_eq!(result.parent(v), parent);
                assert!(component.len() << depth < 2 * n);
                removed[v] = true;
                for a in graph.neighbors(v) {
                    if !removed[a.to] {
                        pending.push((a.to, Some(v), depth + 1));
                    }
                }
            }
        });
    }

    #[test]
    fn test_centroid_branches() {
        for_each_tree(500, |graph| {
            let n = graph.vertices_size();
            let priority = priorities(graph);
            let tree = CentroidDecomposition::from_edges(n, graph.edges.iter().copied());
            for v in graph.vertices() {
                for limit in [2, n] {
                    let mut expected = vec![];
                    for a in graph.neighbors(v).filter(|a| priority[a.to] < priority[v]) {
                        let mut branch = vec![(a.to, v, a.label, 1)];
                        let mut i = 0;
                        while i < branch.len() {
                            let (u, p, _, d) = branch[i];
                            if d < limit {
                                for b in graph.neighbors(u) {
                                    if b.to != p && priority[b.to] < priority[v] {
                                        branch.push((b.to, u, b.label, d + 1));
                                    }
                                }
                            }
                            i += 1;
                        }
                        branch.sort_unstable();
                        expected.push(branch);
                    }
                    let mut actual = vec![];
                    for branch in tree.branches(v) {
                        let mut path = vec![v];
                        let mut entries = vec![];
                        branch.traverse(|p, u, e, d| {
                            path.truncate(d);
                            assert_eq!(path[d - 1], p);
                            path.push(u);
                            entries.push((u, p, e, d));
                            d < limit
                        });
                        entries.sort_unstable();
                        actual.push(entries);
                    }
                    actual.sort_unstable();
                    expected.sort_unstable();
                    assert_eq!(actual, expected);
                }
            }
        });
    }
}
