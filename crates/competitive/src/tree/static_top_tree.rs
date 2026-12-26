use super::XorLinkedRootedTree;

/// A path from the parent of its first vertex to its last vertex.
/// `compress` concatenates paths in that order and must be associative.
/// `close` turns a path into a contribution at its upper endpoint. Closed
/// contributions at the same vertex must commute under `compress`.
/// Closing twice, or closing the lower path before closing a concatenation,
/// must have the same effect as closing the result once. Closing a concatenation
/// whose upper part is closed must be the same as closing only the lower part.
pub trait Cluster: Sized {
    type Vertex;
    type Edge;

    /// A single vertex with its incoming edge (absent at the root).
    /// `size` is its subtree size and `n` is the size of the entire tree.
    fn vertex(vertex: &Self::Vertex, edge: Option<&Self::Edge>, size: usize, n: usize) -> Self;
    fn compress(upper: &Self, lower: &Self) -> Self;
    fn close(path: Self) -> Self;
}

#[derive(Clone)]
pub struct StaticTopTree {
    vertices: Vec<Vertex>,
    children: Vec<[Node; 2]>,
    root: Node,
}

pub struct StaticTopTreeDp<C>
where
    C: Cluster,
{
    leaves: Vec<Leaf<C>>,
    edge_child: Vec<u32>,
    parents: Vec<Link>,
    pairs: Vec<[C; 2]>,
    all: C,
}

impl StaticTopTree {
    /// Takes a nonempty tree. Edge indices follow the input order.
    pub fn from_edges(
        n: usize,
        root: usize,
        edges: impl IntoIterator<Item = (usize, usize)>,
    ) -> Self {
        let mut vertices = vec![
            Vertex {
                size: 1,
                edge: NONE
            };
            n
        ];
        let mut branches = vec![
            Branch {
                heavy: NONE,
                light: NONE,
                next: NONE
            };
            n
        ];
        XorLinkedRootedTree::builder(n)
            .with_eindexed()
            .run(root, edges, |v, p, e| {
                vertices[v].edge = e as u32;
                vertices[p].size += vertices[v].size;
                let mut child = v as u32;
                let heavy = branches[p].heavy;
                if heavy == NONE || vertices[v].size > vertices[heavy as usize].size {
                    std::mem::swap(&mut child, &mut branches[p].heavy);
                }
                if child != NONE {
                    branches[child as usize].next = branches[p].light;
                    branches[p].light = child;
                }
            });
        assert_eq!(vertices[root].size as usize, n);
        let mut builder = Builder {
            vertices: &vertices,
            branches,
            path: Vec::new(),
            children: Vec::with_capacity(n - 1),
        };
        let root = builder.build_path(root as u32);
        Self {
            children: builder.children,
            vertices,
            root,
        }
    }

    pub fn vertices_size(&self) -> usize {
        self.vertices.len()
    }

    pub fn edges_size(&self) -> usize {
        self.children.len()
    }

    pub fn dp<C>(
        &self,
        vertices: impl IntoIterator<Item = C::Vertex>,
        edges: impl IntoIterator<Item = C::Edge>,
    ) -> StaticTopTreeDp<C>
    where
        C: Cluster,
    {
        let n = self.vertices_size();
        let mut edge_child = vec![0; n - 1];
        let mut leaves: Vec<_> = vertices
            .into_iter()
            .enumerate()
            .map(|(v, vertex)| {
                let Vertex { size, edge } = self.vertices[v];
                if edge != NONE {
                    edge_child[edge as usize] = v as u32;
                }
                Leaf {
                    vertex,
                    edge: None,
                    size,
                    parent: Link::ROOT,
                }
            })
            .collect();
        assert_eq!(leaves.len(), n);
        let mut edges = edges.into_iter();
        for &v in &edge_child {
            leaves[v as usize].edge = Some(edges.next().unwrap());
        }
        assert!(edges.next().is_none());

        let mut parents = Vec::with_capacity(n - 1);
        let mut pairs = Vec::with_capacity(n - 1);
        let all = self.evaluate(
            self.root,
            Link::ROOT,
            &mut |v, parent| {
                leaves[v].parent = parent;
                leaves[v].cluster(n)
            },
            &mut |pair, parent| {
                let path = C::compress(&pair[0], &pair[1]);
                parents.push(parent);
                pairs.push(pair);
                path
            },
        );
        StaticTopTreeDp {
            leaves,
            edge_child,
            parents,
            pairs,
            all: C::close(all),
        }
    }

    pub fn fold_all<C>(&self, vertices: &[C::Vertex], edges: &[C::Edge]) -> C
    where
        C: Cluster,
    {
        assert_eq!(vertices.len(), self.vertices_size());
        assert_eq!(edges.len(), self.edges_size());
        C::close(self.evaluate(
            self.root,
            Link::ROOT,
            &mut |v, _| {
                let Vertex { size, edge } = self.vertices[v];
                C::vertex(
                    &vertices[v],
                    edges.get(edge as usize),
                    size as usize,
                    vertices.len(),
                )
            },
            &mut |[left, right], _| C::compress(&left, &right),
        ))
    }

    fn evaluate<C>(
        &self,
        node: Node,
        parent: Link,
        leaf: &mut impl FnMut(usize, Link) -> C,
        merge: &mut impl FnMut([C; 2], Link) -> C,
    ) -> C
    where
        C: Cluster,
    {
        let i = node.index();
        let path = if node.is_leaf() {
            leaf(i, parent)
        } else {
            let [left, right] = self.children[i];
            let a = self.evaluate(left, Link::new(i, 0, left), leaf, merge);
            let b = self.evaluate(right, Link::new(i, 1, right), leaf, merge);
            merge([a, b], parent)
        };
        if node.closed() { C::close(path) } else { path }
    }
}

impl<C> StaticTopTreeDp<C>
where
    C: Cluster,
{
    pub fn get_vertex(&self, vertex: usize) -> &C::Vertex {
        &self.leaves[vertex].vertex
    }

    pub fn apply_vertex<F>(&mut self, vertex: usize, f: F)
    where
        F: FnOnce(&mut C::Vertex),
    {
        f(&mut self.leaves[vertex].vertex);
        self.update(vertex);
    }

    pub fn set_vertex(&mut self, vertex: usize, value: C::Vertex) {
        self.apply_vertex(vertex, |x| *x = value);
    }

    pub fn get_edge(&self, edge: usize) -> &C::Edge {
        self.leaves[self.edge_child[edge] as usize]
            .edge
            .as_ref()
            .unwrap()
    }

    pub fn apply_edge<F>(&mut self, edge: usize, f: F)
    where
        F: FnOnce(&mut C::Edge),
    {
        let v = self.edge_child[edge] as usize;
        f(self.leaves[v].edge.as_mut().unwrap());
        self.update(v);
    }

    pub fn set_edge(&mut self, edge: usize, value: C::Edge) {
        self.apply_edge(edge, |x| *x = value);
    }

    pub fn fold_all(&self) -> &C {
        &self.all
    }

    /// Exposes the path from the original root to `vertex`, including all side branches.
    pub fn fold_path(&self, vertex: usize) -> C
    where
        C: Clone,
    {
        fn concat<C>(upper: Option<C>, lower: Option<C>) -> Option<C>
        where
            C: Cluster,
        {
            match (upper, lower) {
                (Some(a), Some(b)) => Some(C::compress(&a, &b)),
                (a, b) => a.or(b),
            }
        }

        let leaf = &self.leaves[vertex];
        let mut upper = Some(leaf.cluster(self.leaves.len()));
        let mut lower = None;
        let mut tail = None;
        let mut link = leaf.parent;
        while link != Link::ROOT {
            // At a light edge the lower suffix leaves the exposed path.
            if link.closed() {
                tail = concat(concat(upper.take(), lower.take().map(C::close)), tail);
            }
            let pair = &self.pairs[link.index()];
            if link.side() == 0 {
                lower = Some(lower.map_or_else(|| pair[1].clone(), |x| C::compress(&x, &pair[1])));
            } else {
                upper = Some(upper.map_or_else(|| pair[0].clone(), |x| C::compress(&pair[0], &x)));
            }
            link = self.parents[link.index()];
        }
        concat(concat(upper, lower.map(C::close)), tail).unwrap()
    }

    fn update(&mut self, v: usize) {
        let leaf = &self.leaves[v];
        let mut path = leaf.cluster(self.leaves.len());
        let mut link = leaf.parent;
        while link != Link::ROOT {
            if link.closed() {
                path = C::close(path);
            }
            let pair = &mut self.pairs[link.index()];
            let next = if link.side() == 0 {
                C::compress(&path, &pair[1])
            } else {
                C::compress(&pair[0], &path)
            };
            pair[link.side()] = path;
            path = next;
            link = self.parents[link.index()];
        }
        self.all = C::close(path);
    }
}

const NONE: u32 = u32::MAX;

#[derive(Clone, Copy)]
struct Vertex {
    size: u32,
    edge: u32,
}

struct Leaf<C>
where
    C: Cluster,
{
    vertex: C::Vertex,
    edge: Option<C::Edge>,
    size: u32,
    parent: Link,
}

impl<C> Leaf<C>
where
    C: Cluster,
{
    fn cluster(&self, n: usize) -> C {
        C::vertex(&self.vertex, self.edge.as_ref(), self.size as usize, n)
    }
}

// Child references use the high bit for leaves and the low bit for light paths.
#[derive(Clone, Copy)]
struct Node(u32);

impl Node {
    const LEAF: u32 = 1 << 31;

    fn index(self) -> usize {
        ((self.0 & !Self::LEAF) >> 1) as usize
    }

    fn is_leaf(self) -> bool {
        self.0 & Self::LEAF != 0
    }

    fn closed(self) -> bool {
        self.0 & 1 != 0
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Link(u32);

impl Link {
    const ROOT: Self = Self(NONE);

    fn new(index: usize, side: u32, child: Node) -> Self {
        Self((index as u32) << 2 | side << 1 | (child.0 & 1))
    }

    fn index(self) -> usize {
        (self.0 >> 2) as usize
    }

    fn side(self) -> usize {
        (self.0 >> 1 & 1) as usize
    }

    fn closed(self) -> bool {
        self.0 & 1 != 0
    }
}

#[derive(Clone, Copy)]
struct Branch {
    heavy: u32,
    light: u32,
    next: u32,
}

struct Builder<'a> {
    vertices: &'a [Vertex],
    branches: Vec<Branch>,
    path: Vec<(u32, u32)>,
    children: Vec<[Node; 2]>,
}

impl Builder<'_> {
    fn build_path(&mut self, mut v: u32) -> Node {
        let start = self.path.len();
        while v != NONE {
            // Each vertex and each light subtree occupy one position.
            // The second field is the total weight remaining on this path.
            let mut weight = self.vertices[v as usize].size;
            self.path.push((v | Node::LEAF, weight));
            let branch = self.branches[v as usize];
            weight -= 1;
            let mut light = branch.light;
            while light != NONE {
                self.path.push((light, weight));
                weight -= self.vertices[light as usize].size;
                light = self.branches[light as usize].next;
            }
            v = branch.heavy;
        }
        let root = self.merge(start, self.path.len(), 0);
        self.path.truncate(start);
        root
    }

    fn merge(&mut self, l: usize, r: usize, end: u32) -> Node {
        let (v, start) = self.path[l];
        if l + 1 == r {
            return if v & Node::LEAF != 0 {
                Node(Node::LEAF | v << 1)
            } else {
                Node(self.build_path(v).0 | 1)
            };
        }
        // Split at the internal boundary closest to half the total weight.
        let mid = (start + end) / 2;
        let mut m = l + 1 + self.path[l + 1..r].partition_point(|&(_, w)| w > mid);
        if m == r || (m > l + 1 && self.path[m - 1].1 + self.path[m].1 <= start + end) {
            m -= 1;
        }
        let a = self.merge(l, m, self.path[m].1);
        let b = self.merge(m, r, end);
        // Postorder is also the order in which evaluate appends sibling pairs.
        let id = self.children.len() as u32;
        self.children.push([a, b]);
        Node(id << 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        graph::{Graph, UndirectedSparseGraph},
        num::{One, Zero, mint_basic::MInt998244353 as MInt},
        tools::Xorshift,
        tree::{MixedTree, PathTree, StarTree},
    };
    use std::array;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    struct Point {
        sum: MInt,
        cnt: MInt,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    struct Path {
        a: MInt,
        b: MInt,
        sum: MInt,
        cnt: MInt,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    struct PathPair {
        forward: Path,
        reverse: Path,
    }

    impl Path {
        fn point(self) -> Point {
            Point {
                sum: self.sum,
                cnt: self.cnt,
            }
        }

        fn compose(self, other: Self) -> Self {
            Self {
                a: self.a * other.a,
                b: self.b + self.a * other.b,
                sum: self.sum + self.a * other.sum + self.b * other.cnt,
                cnt: self.cnt + other.cnt,
            }
        }
    }

    impl Cluster for PathPair {
        type Vertex = MInt;
        type Edge = (MInt, MInt);

        fn vertex(&v: &MInt, edge: Option<&Self::Edge>, _: usize, _: usize) -> Self {
            let (a, b) = edge.copied().unwrap_or((MInt::one(), MInt::zero()));
            let reverse = Path {
                a,
                b,
                sum: v,
                cnt: MInt::one(),
            };
            Self {
                forward: Path {
                    sum: a * v + b,
                    ..reverse
                },
                reverse,
            }
        }

        fn compress(x: &Self, y: &Self) -> Self {
            Self {
                forward: x.forward.compose(y.forward),
                reverse: y.reverse.compose(x.reverse),
            }
        }

        fn close(path: Self) -> Self {
            let forward = Path {
                a: MInt::one(),
                b: MInt::zero(),
                ..path.forward
            };
            Self {
                forward,
                reverse: forward,
            }
        }
    }

    const MATCHING_NEG_INF: i64 = i64::MIN / 4;

    // Best weight for each matching size, from whether the last vertex is already
    // matched to whether the parent of the first vertex becomes matched.
    struct MatchingCluster([[Vec<i64>; 2]; 2]);

    impl MatchingCluster {
        fn convolve(dst: &mut Vec<i64>, a: &[i64], b: &[i64]) {
            if a.is_empty() || b.is_empty() {
                return;
            }
            let len = a.len() + b.len() - 1;
            if dst.len() < len {
                dst.resize(len, MATCHING_NEG_INF);
            }
            for (i, &x) in a.iter().enumerate() {
                if x == MATCHING_NEG_INF {
                    continue;
                }
                for (j, &y) in b.iter().enumerate() {
                    if y != MATCHING_NEG_INF {
                        dst[i + j] = dst[i + j].max(x + y);
                    }
                }
            }
        }
    }

    impl Cluster for MatchingCluster {
        type Vertex = ();
        type Edge = i64;

        fn vertex(_: &(), edge: Option<&i64>, _: usize, _: usize) -> Self {
            let matched = edge.map_or(vec![], |&weight| vec![MATCHING_NEG_INF, weight]);
            Self([[vec![0], matched], [vec![0], vec![]]])
        }

        fn compress(upper: &Self, lower: &Self) -> Self {
            Self(array::from_fn(|bottom| {
                array::from_fn(|top| {
                    let mut dst = Vec::new();
                    for (a, b) in lower.0[bottom].iter().zip(&upper.0) {
                        Self::convolve(&mut dst, a, &b[top]);
                    }
                    dst
                })
            }))
        }

        fn close(path: Self) -> Self {
            let [[free, matched], _] = path.0;
            Self([[free.clone(), matched], [vec![], free]])
        }
    }

    fn naive_rooted(
        graph: &UndirectedSparseGraph,
        vertices: &[MInt],
        edges: &[(MInt, MInt)],
        root: usize,
    ) -> Point {
        fn dfs(
            graph: &UndirectedSparseGraph,
            vertices: &[MInt],
            edges: &[(MInt, MInt)],
            u: usize,
            p: usize,
            in_edge: Option<usize>,
        ) -> Point {
            let mut point = Point {
                sum: MInt::zero(),
                cnt: MInt::zero(),
            };
            for a in graph.neighbors(u) {
                if a.to != p {
                    let child = dfs(graph, vertices, edges, a.to, u, Some(a.label));
                    point.sum += child.sum;
                    point.cnt += child.cnt;
                }
            }
            let cnt = point.cnt + MInt::one();
            let subtotal = point.sum + vertices[u];
            let (a, b) = in_edge
                .map(|eid| edges[eid])
                .unwrap_or((MInt::one(), MInt::zero()));
            Point {
                sum: a * subtotal + b * cnt,
                cnt,
            }
        }
        dfs(graph, vertices, edges, root, usize::MAX, None)
    }

    fn gen_weights(rng: &mut Xorshift, n: usize, m: usize) -> (Vec<MInt>, Vec<(MInt, MInt)>) {
        let vertices = (0..n)
            .map(|_| MInt::from(rng.random(0u32..10)))
            .collect::<Vec<_>>();
        let edges = (0..m)
            .map(|_| {
                (
                    MInt::from(rng.random(0u32..10)),
                    MInt::from(rng.random(0u32..10)),
                )
            })
            .collect::<Vec<_>>();
        (vertices, edges)
    }

    fn run_fixed_case(graph: &UndirectedSparseGraph, rounds: usize, rng: &mut Xorshift) {
        let n = graph.vertices_size();
        let m = graph.edges_size();
        let (mut vertices, mut edges) = gen_weights(rng, n, m);
        let root = rng.random(0..n);
        let tree = StaticTopTree::from_edges(n, root, graph.edges.iter().copied());
        assert_eq!(
            tree.fold_all::<PathPair>(&vertices, &edges).reverse.point(),
            naive_rooted(graph, &vertices, &edges, root)
        );
        let mut dp = tree.dp::<PathPair>(vertices.clone(), edges.clone());
        assert_eq!(
            dp.fold_all().reverse.point(),
            naive_rooted(graph, &vertices, &edges, root)
        );
        for (v, &vertex) in vertices.iter().enumerate() {
            assert_eq!(*dp.get_vertex(v), vertex);
        }
        for (eid, &edge) in edges.iter().enumerate() {
            assert_eq!(*dp.get_edge(eid), edge);
        }

        for _ in 0..rounds {
            if m == 0 || rng.random(0u32..2) == 0 {
                let v = rng.random(0..n);
                let x = MInt::from(rng.random(0u32..20));
                vertices[v] += x;
                dp.apply_vertex(v, |value| *value += x);
                assert_eq!(*dp.get_vertex(v), vertices[v]);
            } else {
                let eid = rng.random(0..m);
                let edge = (
                    MInt::from(rng.random(0u32..20)),
                    MInt::from(rng.random(0u32..20)),
                );
                edges[eid].0 += edge.0;
                edges[eid].1 += edge.1;
                dp.apply_edge(eid, |value| {
                    value.0 += edge.0;
                    value.1 += edge.1;
                });
                assert_eq!(*dp.get_edge(eid), edges[eid]);
            }
            assert_eq!(
                dp.fold_all().reverse.point(),
                naive_rooted(graph, &vertices, &edges, root)
            );
        }
    }

    fn run_reroot_case(graph: &UndirectedSparseGraph, rounds: usize, rng: &mut Xorshift) {
        let n = graph.vertices_size();
        let m = graph.edges_size();
        let (mut vertices, mut edges) = gen_weights(rng, n, m);
        let root = rng.random(0..n);
        let tree = StaticTopTree::from_edges(n, root, graph.edges.iter().copied());
        let mut dp = tree.dp::<PathPair>(vertices.clone(), edges.clone());
        assert_eq!(
            dp.fold_all().forward.point(),
            naive_rooted(graph, &vertices, &edges, root)
        );

        for _ in 0..rounds {
            if m == 0 || rng.random(0u32..2) == 0 {
                let v = rng.random(0..n);
                let x = MInt::from(rng.random(0u32..20));
                vertices[v] = x;
                dp.set_vertex(v, x);
            } else {
                let eid = rng.random(0..m);
                let edge = (
                    MInt::from(rng.random(0u32..20)),
                    MInt::from(rng.random(0u32..20)),
                );
                edges[eid] = edge;
                dp.set_edge(eid, edge);
            }
            for root in 0..n {
                let got = dp.fold_path(root).reverse.sum;
                let want = naive_rooted(graph, &vertices, &edges, root).sum;
                assert_eq!(got, want, "root={root}");
            }
        }
    }

    #[test]
    fn static_top_tree_fixed() {
        let mut rng = Xorshift::default();
        for n in 1..=256 {
            for graph in [
                rng.random(PathTree(n)),
                rng.random(StarTree(n)),
                UndirectedSparseGraph::from_edges(n, (1..n).map(|v| ((v - 1) / 2, v)).collect()),
            ] {
                run_fixed_case(&graph, 30, &mut rng);
            }
        }
        for _ in 0..200 {
            let graph = rng.random(MixedTree(1..=256usize));
            run_fixed_case(&graph, 40, &mut rng);
        }
    }

    #[test]
    fn static_top_tree_reroot() {
        let mut rng = Xorshift::default();
        for n in 1..=56 {
            for graph in [
                rng.random(PathTree(n)),
                rng.random(StarTree(n)),
                UndirectedSparseGraph::from_edges(n, (1..n).map(|v| ((v - 1) / 2, v)).collect()),
            ] {
                run_reroot_case(&graph, 30, &mut rng);
            }
        }
        for _ in 0..100 {
            let graph = rng.random(MixedTree(1..=56usize));
            run_reroot_case(&graph, 30, &mut rng);
        }
    }

    #[test]
    fn static_top_tree_matching_matches_bruteforce() {
        fn brute_matching(graph: &UndirectedSparseGraph, weights: &[i64]) -> Vec<i64> {
            let mut best = vec![MATCHING_NEG_INF; graph.vertices_size()];
            best[0] = 0;
            for mask in 0usize..1usize << graph.edges_size() {
                let mut used = vec![false; graph.vertices_size()];
                let mut count = 0usize;
                let mut sum = 0i64;
                let mut ok = true;
                for (eid, &(u, v)) in graph.edges.iter().enumerate() {
                    if mask >> eid & 1 == 0 {
                        continue;
                    }
                    if used[u] || used[v] {
                        ok = false;
                        break;
                    }
                    used[u] = true;
                    used[v] = true;
                    count += 1;
                    sum += weights[eid];
                }
                if ok {
                    best[count] = best[count].max(sum);
                }
            }
            best
        }

        let mut rng = Xorshift::default();
        let mut graphs = Vec::new();
        for n in 1..=20 {
            graphs.extend([
                rng.random(PathTree(n)),
                rng.random(StarTree(n)),
                UndirectedSparseGraph::from_edges(n, (1..n).map(|v| ((v - 1) / 2, v)).collect()),
            ]);
        }
        graphs.extend((0..100).map(|_| rng.random(MixedTree(1..=20usize))));
        for (case, graph) in graphs.into_iter().enumerate() {
            let weights = rng
                .random_iter(-20i64..=20)
                .take(graph.edges_size())
                .collect::<Vec<_>>();
            let tree =
                StaticTopTree::from_edges(graph.vertices_size(), 0, graph.edges.iter().copied());
            let cluster =
                tree.fold_all::<MatchingCluster>(&vec![(); graph.vertices_size()], &weights);
            let [_, [_, mut got]] = cluster.0;
            got.resize(graph.vertices_size(), MATCHING_NEG_INF);
            assert_eq!(got, brute_matching(&graph, &weights), "case={case}");
        }
    }
}
