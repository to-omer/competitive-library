use super::{RangeMinimumQuery, RootedTree};
use std::{marker::PhantomData, ops::Range};

pub trait EulerTourKind {
    const USE_LAST: bool = false;
    const USE_VISIT: bool = false;

    fn size(n: usize) -> usize {
        if Self::USE_VISIT {
            2 * n - 1
        } else if Self::USE_LAST {
            2 * n
        } else {
            n
        }
    }
}

mod marker {
    use super::EulerTourKind;

    #[derive(Debug, Clone)]
    pub enum First {}
    #[derive(Debug, Clone)]
    pub enum FirstLast {}
    #[derive(Debug, Clone)]
    pub enum Visit {}

    impl EulerTourKind for First {}
    impl EulerTourKind for FirstLast {
        const USE_LAST: bool = true;
    }
    impl EulerTourKind for Visit {
        const USE_VISIT: bool = true;
    }
}

#[derive(Debug)]
pub struct EulerTourBuilder<'a, K> {
    tree: &'a RootedTree<u32>,
    _marker: PhantomData<fn() -> K>,
}

#[derive(Debug, Clone)]
pub struct EulerTour<K> {
    pub root: usize,
    pub vidx: Vec<[usize; 2]>,
    pub eidx: Vec<[usize; 2]>,
    pub size: usize,
    _marker: PhantomData<fn() -> K>,
}

impl<K> EulerTourBuilder<'_, K>
where
    K: EulerTourKind,
{
    pub fn build_with_trace(self, mut trace: impl FnMut(usize)) -> EulerTour<K> {
        let tour = self.build();
        let mut visits = vec![tour.root; tour.size];
        for (v, &[l, r]) in tour.vidx.iter().enumerate() {
            visits[l] = v;
            if K::USE_LAST {
                visits[r] = v;
            }
        }
        if K::USE_VISIT {
            for (v, p, _) in self.tree.bottom_up_edges() {
                visits[tour.vidx[v][1]] = p;
            }
        }
        visits.into_iter().for_each(&mut trace);
        tour
    }

    pub fn build(&self) -> EulerTour<K> {
        let n = self.tree.vertices_size();
        let root = self.tree.root();
        let size = K::size(n);
        let mut remaining: Vec<u32> = self.tree.subtree_sizes();
        let mut vidx = vec![[0; 2]; n];
        let mut eidx = vec![[0; 2]; n - 1];
        vidx[root][1] = size - usize::from(K::USE_LAST);
        // Each child occupies its subtree plus one return visit in a full tour.
        let stride = if K::USE_LAST || K::USE_VISIT { 2 } else { 1 };
        for (v, p, e) in self.tree.bottom_up_edges().rev() {
            remaining[p] -= remaining[v];
            let l = vidx[p][0] + 1 + (remaining[p] as usize - 1) * stride;
            let r = l + remaining[v] as usize * stride;
            vidx[v] = [l, r - (stride - 1)];
            eidx[e] = [l, r - usize::from(K::USE_VISIT)];
        }
        EulerTour {
            root,
            vidx,
            eidx,
            size,
            _marker: PhantomData,
        }
    }
}

impl EulerTourBuilder<'_, marker::First> {
    pub fn build_with_rearrange<T>(self, s: &[T]) -> (EulerTour<marker::First>, Vec<T>)
    where
        T: Clone,
    {
        assert_eq!(s.len(), self.tree.vertices_size());
        let mut trace = Vec::with_capacity(marker::First::size(s.len()));
        let tour = self.build_with_trace(|u| {
            trace.push(s[u].clone());
        });
        (tour, trace)
    }
}

impl EulerTourBuilder<'_, marker::FirstLast> {
    pub fn build_with_rearrange<T>(
        self,
        s: &[T],
        mut inverse: impl FnMut(T) -> T,
    ) -> (EulerTour<marker::FirstLast>, Vec<T>)
    where
        T: Clone,
    {
        assert_eq!(s.len(), self.tree.vertices_size());
        let mut visited = vec![false; s.len()];
        let mut trace = Vec::with_capacity(marker::FirstLast::size(s.len()));
        let tour = self.build_with_trace(|u| {
            if !visited[u] {
                trace.push(s[u].clone());
                visited[u] = true;
            } else {
                trace.push(inverse(s[u].clone()));
            }
        });
        (tour, trace)
    }
}

impl EulerTourBuilder<'_, marker::Visit> {
    pub fn build_with_rearrange<T>(self, s: &[T]) -> (EulerTour<marker::Visit>, Vec<T>)
    where
        T: Clone,
    {
        assert_eq!(s.len(), self.tree.vertices_size());
        let mut trace = Vec::with_capacity(marker::Visit::size(s.len()));
        let tour = self.build_with_trace(|u| {
            trace.push(s[u].clone());
        });
        (tour, trace)
    }
}

impl RootedTree<u32> {
    /// Records each vertex on entry. The second index is the exclusive subtree end.
    /// `trace` receives the vertex ID on entry.
    pub fn subtree_euler_tour_builder(&self) -> EulerTourBuilder<'_, marker::First> {
        EulerTourBuilder {
            tree: self,
            _marker: PhantomData,
        }
    }

    /// Records entry and exit. The second index is the exit for vertices, one past it for edges.
    /// `trace` receives the vertex ID both times. `inverse` maps its value to the exit value.
    pub fn path_euler_tour_builder(&self) -> EulerTourBuilder<'_, marker::FirstLast> {
        EulerTourBuilder {
            tree: self,
            _marker: PhantomData,
        }
    }

    /// Records entry and every return from a child. The second index is the return to the
    /// parent, or the tour length for the root. `trace` receives the vertex ID at each visit.
    pub fn full_euler_tour_builder(&self) -> EulerTourBuilder<'_, marker::Visit> {
        EulerTourBuilder {
            tree: self,
            _marker: PhantomData,
        }
    }
}

impl<E> RootedTree<E> {
    /// O(1) LCA and distance queries. Use HeavyLightDecomposition for path ranges.
    pub fn lca(&self) -> LowestCommonAncestor {
        let n = self.vertices_size();
        let mut node_to_index = vec![0u32; n];
        let mut depth = vec![0; n];
        let mut index_to_parent = vec![0; n];
        let label_to_node = if self.bottom_up().all(|(v, p)| p < v) {
            // Vertex IDs are already valid RMQ labels. The two traversals are independent.
            for ((v, p), (u, q)) in self.bottom_up().zip(self.bottom_up().rev()) {
                node_to_index[p] += node_to_index[v] + 1;
                depth[u] = depth[q] + 1;
            }
            // Replace descendant counts with right endpoints, then preorder indices.
            for (v, p) in self.bottom_up().rev() {
                let descendants = node_to_index[v];
                node_to_index[v] = node_to_index[p];
                node_to_index[p] -= descendants + 1;
            }
            for (v, p) in self.bottom_up() {
                index_to_parent[node_to_index[v] as usize] = p as u32;
            }
            Vec::new()
        } else {
            let mut size: Vec<u32> = self.subtree_sizes();
            let mut labels = vec![0; n];
            labels[0] = self.root() as u32;
            for (v, p) in self.bottom_up().rev() {
                let parent = node_to_index[p];
                size[p] -= size[v];
                let i = parent + size[p];
                node_to_index[v] = i;
                index_to_parent[i as usize] = parent;
                labels[i as usize] = v as u32;
                depth[v] = depth[p] + 1;
            }
            labels
        };
        LowestCommonAncestor {
            node_to_index,
            label_to_node,
            depth,
            rmq: RangeMinimumQuery::new(index_to_parent),
        }
    }
}

impl EulerTour<marker::First> {
    pub fn get<T>(&self, u: usize, mut f: impl FnMut(usize) -> T) -> T {
        let [l, _] = self.vidx[u];
        f(l)
    }

    pub fn update<T>(&self, u: usize, x: T, mut f: impl FnMut(usize, T)) {
        let [l, _] = self.vidx[u];
        f(l, x);
    }

    pub fn fold<T>(&self, u: usize, mut f: impl FnMut(Range<usize>) -> T) -> T {
        let [l, r] = self.vidx[u];
        f(l..r)
    }

    pub fn range_update<T>(&self, u: usize, x: T, mut f: impl FnMut(Range<usize>, T)) {
        let [l, r] = self.vidx[u];
        f(l..r, x);
    }
}

impl EulerTour<marker::FirstLast> {
    pub fn get<T>(&self, u: usize, mut f: impl FnMut(usize) -> T) -> T {
        let [l, _] = self.vidx[u];
        f(l)
    }

    pub fn update<T>(&self, u: usize, x: T, invx: T, mut f: impl FnMut(usize, T)) {
        let [l, r] = self.vidx[u];
        f(l, x);
        f(r, invx);
    }

    // f: accumulate
    pub fn fold<T>(&self, u: usize, mut f: impl FnMut(usize) -> T) -> T {
        f(self.vidx[u][0])
    }
}

#[derive(Debug)]
pub struct LowestCommonAncestor {
    node_to_index: Vec<u32>,
    label_to_node: Vec<u32>,
    rmq: RangeMinimumQuery<u32>,
    depth: Vec<u32>,
}

impl LowestCommonAncestor {
    #[inline]
    pub fn distance(&self, u: usize, v: usize) -> usize {
        self.depth(u) + self.depth(v) - 2 * self.depth(self.lca(u, v))
    }

    #[inline]
    pub fn depth(&self, u: usize) -> usize {
        self.depth[u] as usize
    }

    pub fn vertices_size(&self) -> usize {
        self.node_to_index.len()
    }

    /// Preorder index in the DFS used by this LCA structure.
    pub fn dfs_index(&self, v: usize) -> usize {
        self.node_to_index[v] as usize
    }

    #[inline]
    pub fn lca(&self, u: usize, v: usize) -> usize {
        if u == v {
            return u;
        }
        let u = self.node_to_index[u] as usize;
        let v = self.node_to_index[v] as usize;
        let label = self.rmq.fold(u.min(v) + 1, u.max(v) + 1) as usize;
        if self.label_to_node.is_empty() {
            label
        } else {
            self.label_to_node[label] as usize
        }
    }

    /// The common subpath, possibly a single vertex, oriented from a towards b.
    pub fn path_intersection(&self, [a, b]: [usize; 2], [c, d]: [usize; 2]) -> Option<[usize; 2]> {
        // In a triple, two equal LCAs cancel, leaving the projection onto the opposite path.
        let cd = self.lca(c, d);
        let ac = self.lca(a, c);
        let bc = self.lca(b, c);
        let x = cd ^ ac ^ self.lca(a, d);
        let y = cd ^ bc ^ self.lca(b, d);
        (x != y || x == self.lca(a, b) ^ ac ^ bc).then_some([x, y])
    }

    /// Returns the union if it is a single path. Disjoint paths have no connecting edge.
    pub fn path_union(&self, [a, b]: [usize; 2], [c, d]: [usize; 2]) -> Option<[usize; 2]> {
        let ab = self.distance(a, b);
        let cd = self.distance(c, d);
        let ac = self.distance(a, c);
        let bd = self.distance(b, d);
        let ad = self.distance(a, d);
        let bc = self.distance(b, c);
        let sum = ab + cd;
        if sum < (ac + bd).max(ad + bc) {
            return None;
        }
        // The shorter pairing omits the common edges, the longer counts them twice.
        let twice_len = sum + (ac + bd).min(ad + bc);
        [
            (ab, [a, b]),
            (cd, [c, d]),
            (ac, [a, c]),
            (bd, [b, d]),
            (ad, [a, d]),
            (bc, [b, c]),
        ]
        .into_iter()
        .find_map(|(len, path)| (2 * len == twice_len).then_some(path))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        algebra::{AdditiveOperation, RangeSumRangeAdd},
        crecurse,
        data_structure::{LazySegmentTree, SegmentTree},
        graph::Graph,
        tools::Xorshift,
        tree::MixedTree,
    };

    #[test]
    fn test_builder() {
        let mut rng = Xorshift::default();
        for n in 1..=200 {
            let tree = rng.random(MixedTree(n));
            let root = rng.random(0..n);
            let rooted = tree.rooted_tree(root);
            let labels: Vec<_> = (1..=n as i64).collect();
            let (et1, first) = rooted
                .subtree_euler_tour_builder()
                .build_with_rearrange(&labels);
            let (et2, both) = rooted
                .path_euler_tour_builder()
                .build_with_rearrange(&labels, |x| -x);
            let (et3, visit) = rooted
                .full_euler_tour_builder()
                .build_with_rearrange(&labels);
            assert_eq!((et1.size, et2.size, et3.size), (n, 2 * n, 2 * n - 1));
            assert_eq!((et1.root, et2.root, et3.root), (root, root, root));
            assert_eq!(et1.vidx[root], [0, n]);
            assert_eq!(et2.vidx[root], [0, 2 * n - 1]);
            assert_eq!(et3.vidx[root], [0, 2 * n - 1]);
            for (indices, values, last, returns) in [
                (&et1.vidx, &first, false, false),
                (&et2.vidx, &both, true, false),
                (&et3.vidx, &visit, false, true),
            ] {
                let mut expected = Vec::new();
                crecurse!(
                    [expected: Vec<i64>],
                    fn dfs(v: usize, p: usize) {
                        let start = expected.len();
                        expected.push(labels[v]);
                        let mut children: Vec<_> = tree
                            .neighbors(v)
                            .map(|a| a.to)
                            .filter(|&u| u != p)
                            .collect();
                        children.sort_unstable_by_key(|&u| indices[u][0]);
                        for u in children {
                            dfs!(u, v);
                            if returns {
                                expected.push(labels[v]);
                            }
                        }
                        assert_eq!(indices[v], [start, expected.len()]);
                        if last {
                            expected.push(-labels[v]);
                        }
                    }
                )(root, !0);
                assert_eq!(values, &expected);
            }
            let trace: Vec<_> = visit.into_iter().map(|v| v as usize - 1).collect();
            for (e, &(x, y)) in tree.edges.iter().enumerate() {
                let [l, r] = et3.eidx[e];
                let (p, v) = (trace[l - 1], trace[l]);
                assert!((p, v) == (x, y) || (p, v) == (y, x));
                assert_eq!((trace[r - 1], trace[r]), (v, p));
                assert_eq!(et3.vidx[v], [l, r]);
                assert_eq!(et1.eidx[e], et1.vidx[v]);
                assert_eq!(et2.eidx[e], [et2.vidx[v][0], et2.vidx[v][1] + 1]);
            }
        }
    }

    #[test]
    fn test_subtree_euler_tour() {
        const A: i64 = 1_000_000;
        let mut rng = Xorshift::default();
        for _ in 0..200 {
            let n = rng.random(1..=200);
            let tree = rng.random(MixedTree(n));
            let root = rng.random(0..n);
            let mut a: Vec<_> = rng.random_iter(0..A).take(n).collect();
            let (et, arr) = tree
                .rooted_tree(root)
                .subtree_euler_tour_builder()
                .build_with_rearrange(&a);
            let mut seg = LazySegmentTree::<RangeSumRangeAdd<i64>>::from_keys(arr.into_iter());
            for _ in 0..200 {
                match rng.random(0..4) {
                    0 => {
                        let u = rng.random(0..n);
                        let result = et.get(u, |idx| seg.get(idx)).0;
                        let expected = a[u];
                        assert_eq!(result, expected);
                    }
                    1 => {
                        let u = rng.random(0..n);
                        let x = rng.random(0..A);
                        et.update(u, x, |i, x| seg.update(i..=i, x));
                        a[u] += x;
                    }
                    2 => {
                        let u = rng.random(0..n);
                        let result = et.fold(u, |r| seg.fold(r)).0;
                        let mut expected = 0;
                        crecurse!(
                            unsafe fn dfs(v: usize, p: usize, b: bool) {
                                let b = b || v == u;
                                if b {
                                    expected += a[v];
                                }
                                for a in tree.neighbors(v) {
                                    if a.to != p {
                                        dfs!(a.to, v, b);
                                    }
                                }
                            }
                        )(root, !0, false);
                        assert_eq!(result, expected);
                    }
                    _ => {
                        let u = rng.random(0..n);
                        let x = rng.random(0..A);
                        et.range_update(u, x, |r, x| seg.update(r, x));
                        crecurse!(
                            unsafe fn dfs(v: usize, p: usize, b: bool) {
                                let b = b || v == u;
                                if b {
                                    a[v] += x;
                                }
                                for a in tree.neighbors(v) {
                                    if a.to != p {
                                        dfs!(a.to, v, b);
                                    }
                                }
                            }
                        )(root, !0, false);
                    }
                }
            }
        }
    }

    #[test]
    fn test_path_euler_tour() {
        const A: i64 = 1_000_000;
        let mut rng = Xorshift::default();
        for _ in 0..200 {
            let n = rng.random(1..=200);
            let tree = rng.random(MixedTree(n));
            let root = rng.random(0..n);
            let mut a: Vec<_> = rng.random_iter(0..A).take(n).collect();
            let (et, arr) = tree
                .rooted_tree(root)
                .path_euler_tour_builder()
                .build_with_rearrange(&a, |x| -x);
            let mut seg = SegmentTree::<AdditiveOperation<i64>>::from_vec(arr);
            for _ in 0..200 {
                match rng.random(0..3) {
                    0 => {
                        let u = rng.random(0..n);
                        let result = et.get(u, |idx| seg.get(idx));
                        let expected = a[u];
                        assert_eq!(result, expected);
                    }
                    1 => {
                        let u = rng.random(0..n);
                        let x = rng.random(0..A);
                        let invx = -x;
                        et.update(u, x, invx, |i, x| seg.update(i, x));
                        a[u] += x;
                    }
                    _ => {
                        let u = rng.random(0..n);
                        let result = et.fold(u, |k| seg.fold(0..=k));
                        let mut expected = 0;
                        crecurse!(
                            unsafe fn dfs(v: usize, p: usize) -> bool {
                                if v == u {
                                    expected += a[v];
                                    return true;
                                }
                                for adj in tree.neighbors(v) {
                                    if adj.to != p && dfs!(adj.to, v) {
                                        expected += a[v];
                                        return true;
                                    }
                                }
                                false
                            }
                        )(root, !0);
                        assert_eq!(result, expected);
                    }
                }
            }
        }
    }

    #[test]
    fn test_lca() {
        let mut rng = Xorshift::default();
        let non_preorder = RootedTree::from_ordered_parents([0, 0, 1]).lca();
        assert_eq!(non_preorder.lca(1, 3), 1);
        assert_eq!(non_preorder.lca(2, 3), 0);
        for n in 1..=200 {
            let tree = rng.random(MixedTree(n));
            let root = rng.random(0..n);
            let rooted = RootedTree::from_edges(n, root, tree.edges.iter().copied());
            let parents = rooted.parents();
            let dfs = rooted.dfs_preorder();
            let order = dfs.dfs_order();
            let lca = rooted.lca();
            let mut labels = vec![0; n];
            let mut ordered = Vec::with_capacity(n - 1);
            let mut depth = vec![0; n];
            for (i, &u) in order.iter().enumerate().skip(1) {
                labels[u] = i;
                ordered.push(labels[parents[u]]);
                depth[u] = depth[parents[u]] + 1;
            }
            let relabeled = RootedTree::from_ordered_parents(ordered).lca();
            for u in 0..n {
                assert_eq!(relabeled.depth(labels[u]), depth[u]);
                assert_eq!(lca.depth(u), depth[u]);
            }
            for _ in 0..200 {
                let u = rng.random(0..n);
                let v = rng.random(0..n);
                let expected = crecurse!(
                    unsafe fn dfs(w: usize, p: usize) -> Result<usize, [bool; 2]> {
                        let mut found = [false; 2];
                        if w == u {
                            found[0] = true;
                        }
                        if w == v {
                            found[1] = true;
                        }
                        for adj in tree.neighbors(w) {
                            if adj.to != p {
                                match dfs!(adj.to, w) {
                                    Ok(lca) => return Ok(lca),
                                    Err(res) => {
                                        for i in 0..2 {
                                            if res[i] {
                                                found[i] = true;
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        if found[0] && found[1] {
                            Ok(w)
                        } else {
                            Err(found)
                        }
                    }
                )(root, !0)
                .unwrap();
                assert_eq!(relabeled.lca(labels[u], labels[v]), labels[expected]);
                assert_eq!(lca.lca(u, v), expected);
                assert_eq!(
                    lca.distance(u, v),
                    depth[u] + depth[v] - 2 * depth[expected]
                );
            }
        }
    }

    #[test]
    fn path_sets() {
        use crate::tools::testutil::for_each_tree;

        let mut rng = Xorshift::default();
        for_each_tree(15, |g| {
            let n = g.vertices_size();
            let lca = g.rooted_tree(rng.random(0..n)).lca();
            let mut paths = vec![vec![0u32; n]; n];
            let mut is_path = vec![false; 1 << n];
            for (a, row) in paths.iter_mut().enumerate() {
                let mut stack = vec![(a, 0)];
                while let Some((v, mask)) = stack.pop() {
                    row[v] = mask | 1 << v;
                    is_path[row[v] as usize] = true;
                    for e in g.neighbors(v) {
                        if mask >> e.to & 1 == 0 {
                            stack.push((e.to, row[v]));
                        }
                    }
                }
            }
            let mask = |[u, v]: [usize; 2]| paths[u][v];
            for a in 0..n {
                for b in 0..n {
                    for c in 0..n {
                        for d in 0..n {
                            let (x, y) = (paths[a][b], paths[c][d]);
                            let common = lca.path_intersection([a, b], [c, d]);
                            assert_eq!(common.map(mask), (x & y != 0).then_some(x & y));
                            if let Some([u, v]) = common {
                                assert_eq!(paths[a][u] & paths[v][b], u32::from(u == v) << u);
                            }
                            let union = lca.path_union([a, b], [c, d]);
                            let single = x & y != 0 && is_path[(x | y) as usize];
                            assert_eq!(union.map(mask), single.then_some(x | y));
                        }
                    }
                }
            }
        });
    }
}
