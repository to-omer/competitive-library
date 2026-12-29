use super::{CartesianTree, Monoid, RootedTree};
use std::ops::Range;

/// Use for subtree intervals, path folds or mixed O(log n) path queries.
/// For LCA and distance alone use LowestCommonAncestor. For jumps alone use
/// LevelAncestor on root paths or TreeJump on arbitrary paths. For path folds
/// over a group use TreePathIndex.
#[derive(Clone, Debug)]
pub struct HeavyLightDecomposition {
    index: Vec<u32>,
    chain: Vec<Chain>,
    order: Vec<usize>,
    size: Vec<u32>,
}

#[derive(Clone, Copy, Debug)]
struct Chain {
    head: u32,
    parent: u32,
}

impl<E> RootedTree<E> {
    pub fn hld(&self) -> HeavyLightDecomposition {
        let n = self.vertices_size();
        let mut sub = vec![(1u32, 0u32, !0u32); n];
        for (v, p) in self.bottom_up() {
            let len = sub[v].0;
            let (size, max, heavy) = &mut sub[p];
            *size += len;
            if *max < len {
                *max = len;
                *heavy = v as u32;
            }
        }
        let mut index = vec![0; n];
        let mut chain = vec![
            Chain {
                head: 0,
                parent: !0
            };
            n
        ];
        let mut order = vec![0; n];
        let mut size = vec![0; n];
        order[0] = self.root();
        size[0] = n as u32;
        for (v, p) in self.bottom_up().rev() {
            let parent = index[p];
            let len = sub[v].0;
            // Light subtrees take space from the right of the parent's interval.
            // This leaves its first slot free for the heavy child in any processing order.
            let i = if sub[p].2 == v as u32 {
                chain[parent as usize + 1] = chain[parent as usize];
                parent + 1
            } else {
                sub[p].0 -= len;
                let head = parent + sub[p].0;
                chain[head as usize] = Chain { head, parent };
                head
            };
            index[v] = i;
            order[i as usize] = v;
            size[i as usize] = len;
        }
        HeavyLightDecomposition {
            index,
            chain,
            order,
            size,
        }
    }
}

impl HeavyLightDecomposition {
    #[inline]
    pub fn len(&self) -> usize {
        self.order.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.order.is_empty()
    }

    #[inline]
    pub fn root(&self) -> usize {
        self.order[0]
    }

    #[inline]
    pub fn parent(&self, v: usize) -> Option<usize> {
        let i = self.index(v);
        if i == 0 {
            return None;
        }
        let c = self.chain[i];
        Some(
            self.order[if c.head as usize == i {
                c.parent as usize
            } else {
                i - 1
            }],
        )
    }

    #[inline]
    pub fn index(&self, v: usize) -> usize {
        self.index[v] as usize
    }

    #[inline]
    pub fn vertex(&self, index: usize) -> usize {
        self.order[index]
    }

    /// Reorders values indexed by vertex into DFS order.
    pub fn rearrange<T>(&self, values: &[T]) -> Vec<T>
    where
        T: Clone,
    {
        assert_eq!(values.len(), self.len());
        self.order.iter().map(|&v| values[v].clone()).collect()
    }

    /// DFS index of the first vertex on the heavy chain containing `index`.
    #[inline]
    pub fn chain_head(&self, index: usize) -> usize {
        self.chain[index].head as usize
    }

    #[inline]
    pub fn subtree_size(&self, v: usize) -> usize {
        self.size[self.index(v)] as usize
    }

    #[inline]
    pub fn subtree_range(&self, v: usize) -> Range<usize> {
        let i = self.index(v);
        i..i + self.size[i] as usize
    }

    /// Possibly empty DFS-index ranges before and after the subtree of `v`.
    #[inline]
    pub fn outside_subtree_ranges(&self, v: usize) -> [Range<usize>; 2] {
        let range = self.subtree_range(v);
        [0..range.start, range.end..self.len()]
    }

    #[inline]
    pub fn is_ancestor(&self, ancestor: usize, v: usize) -> bool {
        self.subtree_range(ancestor).contains(&self.index(v))
    }

    #[inline]
    pub fn kth_ancestor(&self, v: usize, mut k: usize) -> Option<usize> {
        let mut i = self.index(v);
        loop {
            let c = self.chain[i];
            let len = i - c.head as usize;
            if k <= len {
                return Some(self.order[i - k]);
            }
            if c.head == 0 {
                return None;
            }
            k -= len + 1;
            i = c.parent as usize;
        }
    }

    #[inline]
    pub fn lca(&self, u: usize, v: usize) -> usize {
        let (mut a, mut b) = (self.index(u), self.index(v));
        while self.chain[a].head != self.chain[b].head {
            if a > b {
                a = self.chain[a].parent as usize;
            } else {
                b = self.chain[b].parent as usize;
            }
        }
        self.order[a.min(b)]
    }

    #[inline]
    pub fn distance(&self, u: usize, v: usize) -> usize {
        let mut distance = 0;
        self.path_edges(u, v, |l, r| distance += r - l);
        distance
    }

    #[inline]
    pub fn jump(&self, u: usize, v: usize, mut k: usize) -> Option<usize> {
        let (mut a, mut b) = (self.index(u), self.index(v));
        let mut down = 0;
        while self.chain[a].head != self.chain[b].head {
            if a > b {
                let len = a - self.chain[a].head as usize + 1;
                if k < len {
                    return Some(self.order[a - k]);
                }
                k -= len;
                a = self.chain[a].parent as usize;
            } else {
                down += b - self.chain[b].head as usize + 1;
                b = self.chain[b].parent as usize;
            }
        }
        if a >= b {
            if k <= a - b {
                return Some(self.order[a - k]);
            }
            k -= a - b;
        } else {
            down += b - a;
        }
        down.checked_sub(k).and_then(|k| self.kth_ancestor(v, k))
    }

    /// Calls `f` once for each nonempty DFS-index range on the vertex path.
    /// The callback order is unspecified.
    #[inline]
    pub fn path_vertices<F: FnMut(usize, usize)>(&self, u: usize, v: usize, f: F) {
        self.path(u, v, false, f);
    }

    /// Calls `f` once for each nonempty DFS-index range on the edge path.
    /// Each index represents the deeper endpoint of an edge. The callback order is unspecified.
    #[inline]
    pub fn path_edges<F: FnMut(usize, usize)>(&self, u: usize, v: usize, f: F) {
        self.path(u, v, true, f);
    }

    /// Collects the ranges of `path_vertices` for operations on several ranges,
    /// such as `WaveletMatrix::quantile_in_ranges`.
    pub fn path_vertex_ranges(&self, u: usize, v: usize) -> Vec<Range<usize>> {
        let mut ranges = vec![];
        self.path_vertices(u, v, |l, r| ranges.push(l..r));
        ranges
    }

    /// As in `path_vertex_ranges`, for `path_edges`.
    pub fn path_edge_ranges(&self, u: usize, v: usize) -> Vec<Range<usize>> {
        let mut ranges = vec![];
        self.path_edges(u, v, |l, r| ranges.push(l..r));
        ranges
    }

    #[inline]
    fn path<F: FnMut(usize, usize)>(&self, u: usize, v: usize, is_edge: bool, mut f: F) {
        let (mut a, mut b) = (self.index(u), self.index(v));
        let (mut x, mut y) = (self.chain[a], self.chain[b]);
        while x.head != y.head {
            if a > b {
                f(x.head as usize, a + 1);
                a = x.parent as usize;
                x = self.chain[a];
            } else {
                f(y.head as usize, b + 1);
                b = y.parent as usize;
                y = self.chain[b];
            }
        }
        let l = a.min(b) + usize::from(is_edge);
        let r = a.max(b) + 1;
        if l < r {
            f(l, r);
        }
    }

    /// Folds a vertex path in `u`-to-`v` order.
    /// `forward` folds a DFS-index range from left to right, and `reverse` folds it from right to
    /// left.
    #[inline]
    pub fn fold_vertices<
        M: Monoid,
        F1: FnMut(usize, usize) -> M::T,
        F2: FnMut(usize, usize) -> M::T,
    >(
        &self,
        u: usize,
        v: usize,
        forward: F1,
        reverse: F2,
    ) -> M::T {
        self.fold::<M, _, _>(u, v, false, forward, reverse)
    }

    /// Folds an edge path in `u`-to-`v` order.
    /// Each index represents the deeper endpoint of an edge. `forward` folds a DFS-index range
    /// from left to right, and `reverse` folds it from right to left.
    #[inline]
    pub fn fold_edges<
        M: Monoid,
        F1: FnMut(usize, usize) -> M::T,
        F2: FnMut(usize, usize) -> M::T,
    >(
        &self,
        u: usize,
        v: usize,
        forward: F1,
        reverse: F2,
    ) -> M::T {
        self.fold::<M, _, _>(u, v, true, forward, reverse)
    }

    #[inline]
    fn fold<M: Monoid, F1: FnMut(usize, usize) -> M::T, F2: FnMut(usize, usize) -> M::T>(
        &self,
        u: usize,
        v: usize,
        is_edge: bool,
        mut forward: F1,
        mut reverse: F2,
    ) -> M::T {
        let (mut u, mut v) = (self.index(u), self.index(v));
        let (mut left, mut right) = (M::unit(), M::unit());
        while self.chain[u].head != self.chain[v].head {
            if u > v {
                left = M::operate(&left, &reverse(self.chain[u].head as usize, u + 1));
                u = self.chain[u].parent as usize;
            } else {
                right = M::operate(&forward(self.chain[v].head as usize, v + 1), &right);
                v = self.chain[v].parent as usize;
            }
        }
        let middle = if u > v {
            reverse(v + usize::from(is_edge), u + 1)
        } else {
            forward(u + usize::from(is_edge), v + 1)
        };
        M::operate(&M::operate(&left, &middle), &right)
    }

    /// Calls `answer(state, v)` with exactly the subtree of v added.
    /// Start with an empty state. `clear` receives all its vertices and must empty it.
    /// The heavy child's state is retained, so each vertex is added O(log n) times.
    pub fn dsu_on_tree<S>(
        &self,
        state: &mut S,
        mut add: impl FnMut(&mut S, usize),
        mut answer: impl FnMut(&mut S, usize),
        mut clear: impl FnMut(&mut S, &[usize]),
    ) {
        let mut kept = 0;
        for i in (0..self.len()).rev() {
            let subtree = &self.order[i..i + self.size[i] as usize];
            for &u in &subtree[1 + kept..] {
                add(state, u);
            }
            add(state, subtree[0]);
            answer(state, subtree[0]);
            kept = if self.chain[i].head as usize == i {
                clear(state, subtree);
                0
            } else {
                subtree.len()
            };
        }
    }
}

pub struct HeavyLightPathFold<'a, M: Monoid> {
    tree: &'a HeavyLightDecomposition,
    nodes: Vec<PathFoldNode<M::T>>,
}

struct PathFoldNode<T> {
    parent: u32,
    children: [u32; 2],
    priority: u32,
    value: T,
    aggregate: [T; 2],
    prefix: [T; 2],
}

impl HeavyLightDecomposition {
    /// `values` is indexed by vertex, not by DFS index.
    pub fn build_fold<M: Monoid>(&self, values: &[M::T]) -> HeavyLightPathFold<'_, M> {
        assert_eq!(values.len(), self.len());
        let mut fold = HeavyLightPathFold {
            tree: self,
            nodes: self
                .order
                .iter()
                .map(|&v| PathFoldNode {
                    parent: u32::MAX,
                    children: [u32::MAX; 2],
                    priority: 0,
                    value: values[v].clone(),
                    aggregate: [values[v].clone(), values[v].clone()],
                    prefix: [values[v].clone(), values[v].clone()],
                })
                .collect(),
        };
        let mut start = 0;
        let mut priorities = Vec::new();
        let mut stack = Vec::new();
        while start < self.len() {
            let mut end = start + 1;
            while end < self.len() && self.chain[end].head as usize == start {
                end += 1;
            }
            priorities.clear();
            let mut sum = 0usize;
            for i in start..end {
                let weight = self.size[i] as usize
                    - if i + 1 < end {
                        self.size[i + 1] as usize
                    } else {
                        0
                    };
                let priority = (sum ^ (sum + weight)).ilog2();
                sum += weight;
                fold.nodes[i].priority = priority;
                priorities.push(std::cmp::Reverse(priority));
            }
            let cartesian = CartesianTree::new(&priorities);
            for i in start..end {
                let parent = cartesian.parents[i - start];
                fold.nodes[i].parent = if parent == usize::MAX {
                    u32::MAX
                } else {
                    (parent + start) as u32
                };
                fold.nodes[i].children = cartesian.children[i - start].map(|v| {
                    if v == usize::MAX {
                        u32::MAX
                    } else {
                        (v + start) as u32
                    }
                });
            }
            stack.clear();
            stack.push(cartesian.root + start);
            let mut i = 0;
            while i < stack.len() {
                stack.extend(
                    fold.nodes[stack[i]]
                        .children
                        .into_iter()
                        .filter(|&v| v != u32::MAX)
                        .map(|v| v as usize),
                );
                i += 1;
            }
            for &i in stack.iter().rev() {
                fold.pull(i);
            }
            start = end;
        }
        fold
    }
}

impl<M: Monoid> HeavyLightPathFold<'_, M> {
    #[inline(always)]
    fn pull(&mut self, i: usize) {
        let [l, r] = self.nodes[i].children.map(|v| {
            if v == u32::MAX {
                usize::MAX
            } else {
                v as usize
            }
        });
        self.nodes[i].prefix = if l == usize::MAX {
            [self.nodes[i].value.clone(), self.nodes[i].value.clone()]
        } else {
            [
                M::operate(&self.nodes[l].aggregate[0], &self.nodes[i].value),
                M::operate(&self.nodes[i].value, &self.nodes[l].aggregate[1]),
            ]
        };
        self.nodes[i].aggregate = if r == usize::MAX {
            self.nodes[i].prefix.clone()
        } else {
            [
                M::operate(&self.nodes[i].prefix[0], &self.nodes[r].aggregate[0]),
                M::operate(&self.nodes[r].aggregate[1], &self.nodes[i].prefix[1]),
            ]
        };
    }

    pub fn set(&mut self, vertex: usize, value: M::T) {
        let mut i = self.tree.index(vertex);
        self.nodes[i].value = value;
        while i != usize::MAX {
            self.pull(i);
            i = if self.nodes[i].parent == u32::MAX {
                usize::MAX
            } else {
                self.nodes[i].parent as usize
            };
        }
    }

    fn fold_prefix<const REVERSE: bool>(&self, k: usize) -> M::T {
        let mut result = M::unit();
        let mut i = k;
        while i != usize::MAX {
            if i <= k {
                result = if REVERSE {
                    M::operate(&result, &self.nodes[i].prefix[1])
                } else {
                    M::operate(&self.nodes[i].prefix[0], &result)
                };
            }
            i = if self.nodes[i].parent == u32::MAX {
                usize::MAX
            } else {
                self.nodes[i].parent as usize
            };
        }
        result
    }

    fn fold_range<const REVERSE: bool>(&self, l: usize, r: usize) -> M::T {
        let (mut u, mut v) = (l, r);
        let (mut left, mut right) = (M::unit(), M::unit());
        while u != v {
            if self.nodes[u].priority < self.nodes[v].priority {
                if u >= l {
                    let child = self.nodes[u].children[1];
                    if REVERSE {
                        left = M::operate(&self.nodes[u].value, &left);
                        if child != u32::MAX {
                            left = M::operate(&self.nodes[child as usize].aggregate[1], &left);
                        }
                    } else {
                        left = M::operate(&left, &self.nodes[u].value);
                        if child != u32::MAX {
                            left = M::operate(&left, &self.nodes[child as usize].aggregate[0]);
                        }
                    }
                }
                u = self.nodes[u].parent as usize;
            } else {
                if v <= r {
                    right = if REVERSE {
                        M::operate(&right, &self.nodes[v].prefix[1])
                    } else {
                        M::operate(&self.nodes[v].prefix[0], &right)
                    };
                }
                v = self.nodes[v].parent as usize;
            }
        }
        if REVERSE {
            M::operate(&M::operate(&right, &self.nodes[u].value), &left)
        } else {
            M::operate(&M::operate(&left, &self.nodes[u].value), &right)
        }
    }

    /// Folds the vertex values in `u`-to-`v` order.
    #[inline(always)]
    pub fn fold_vertices(&self, u: usize, v: usize) -> M::T {
        self.fold(u, v, false)
    }

    /// As in `fold_vertices`, for edges stored at their deeper endpoints.
    #[inline(always)]
    pub fn fold_edges(&self, u: usize, v: usize) -> M::T {
        self.fold(u, v, true)
    }

    /// Returns the number of vertices from `u` toward `v` whose prefix folds
    /// satisfy a monotone predicate. `HeavyLightDecomposition::jump` with this count
    /// gives the first vertex that fails.
    pub fn partition_point_acc_vertices<P>(&self, u: usize, v: usize, pred: P) -> usize
    where
        P: FnMut(&M::T) -> bool,
    {
        self.partition_point(u, v, false, pred)
    }

    /// As in `partition_point_acc_vertices`, for edges stored at their deeper endpoints.
    /// `jump` with this count gives the last vertex reached.
    pub fn partition_point_acc_edges<P>(&self, u: usize, v: usize, pred: P) -> usize
    where
        P: FnMut(&M::T) -> bool,
    {
        self.partition_point(u, v, true, pred)
    }

    #[inline(always)]
    fn fold(&self, u: usize, v: usize, is_edge: bool) -> M::T {
        let (mut u, mut v) = (self.tree.index(u), self.tree.index(v));
        let (mut left, mut right) = (M::unit(), M::unit());
        while self.tree.chain[u].head != self.tree.chain[v].head {
            if u > v {
                left = M::operate(&left, &self.fold_prefix::<true>(u));
                u = self.tree.chain[u].parent as usize;
            } else {
                right = M::operate(&self.fold_prefix::<false>(v), &right);
                v = self.tree.chain[v].parent as usize;
            }
        }
        let skip = usize::from(is_edge);
        let middle = if is_edge && u == v {
            M::unit()
        } else if u > v {
            self.fold_range::<true>(v + skip, u)
        } else {
            self.fold_range::<false>(u + skip, v)
        };
        M::operate(&M::operate(&left, &middle), &right)
    }

    fn partition_point<P>(&self, u: usize, v: usize, is_edge: bool, mut pred: P) -> usize
    where
        P: FnMut(&M::T) -> bool,
    {
        let mut acc = M::unit();
        let mut count = 0;
        let mut visit = |l: usize, r: usize, reverse: bool| {
            if l == r {
                return true;
            }
            let mut accept = |part: &M::T| {
                let next = M::operate(&acc, part);
                if !pred(&next) {
                    return false;
                }
                acc = next;
                true
            };
            let failed = if reverse {
                self.first_failure::<true>(l, r, &mut accept)
            } else {
                self.first_failure::<false>(l, r, &mut accept)
            };
            count += failed.map_or(r - l, |i| if reverse { r - 1 - i } else { i - l });
            failed.is_none()
        };
        let (mut a, mut b) = (self.tree.index(u), self.tree.index(v));
        // Each light edge at least doubles subtree size in the upward direction.
        let mut down = [0u32; u32::BITS as usize];
        let mut depth = 0;
        while self.tree.chain[a].head != self.tree.chain[b].head {
            if a > b {
                let c = self.tree.chain[a];
                if !visit(c.head as usize, a + 1, true) {
                    return count;
                }
                a = c.parent as usize;
            } else {
                down[depth] = b as u32;
                depth += 1;
                b = self.tree.chain[b].parent as usize;
            }
        }
        if visit(a.min(b) + usize::from(is_edge), a.max(b) + 1, a > b) {
            for &i in down[..depth].iter().rev() {
                let i = i as usize;
                if !visit(self.tree.chain[i].head as usize, i + 1, false) {
                    break;
                }
            }
        }
        count
    }

    fn first_failure<const REVERSE: bool>(
        &self,
        l: usize,
        r: usize,
        mut accept: impl FnMut(&M::T) -> bool,
    ) -> Option<usize> {
        if self.tree.chain[l].head as usize == l && accept(&self.fold_prefix::<REVERSE>(r - 1)) {
            return None;
        }
        let dir = usize::from(!REVERSE);
        let (mut i, end) = if REVERSE { (r - 1, l) } else { (l, r - 1) };
        let mut child = loop {
            let node = &self.nodes[i];
            if !accept(&node.value) {
                return Some(i);
            }
            if i == end {
                return None;
            }
            // The next ancestor in traversal order bounds the intervening subtree.
            let mut next = node.parent;
            while next != u32::MAX && ((next as usize > i) == REVERSE) {
                next = self.nodes[next as usize].parent;
            }
            let child = node.children[dir];
            if !(l..r).contains(&(next as usize))
                || (child != u32::MAX && !accept(&self.nodes[child as usize].aggregate[dir ^ 1]))
            {
                break child;
            }
            i = next as usize;
        };
        while child != u32::MAX {
            let i = child as usize;
            let node = &self.nodes[i];
            let first = node.children[dir ^ 1];
            if !(l..r).contains(&i)
                || (first != u32::MAX && !accept(&self.nodes[first as usize].aggregate[dir ^ 1]))
            {
                child = first;
            } else {
                if !accept(&node.value) {
                    return Some(i);
                }
                if i == end {
                    return None;
                }
                child = node.children[dir];
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        algebra::{AdditiveOperation, ConcatenateOperation},
        graph::UndirectedSparseGraph,
        tools::{
            Xorshift,
            testutil::{exhaustive_sequences, for_each_tree, parent_and_depth, tree_path},
        },
        tree::{MixedTree, PathTree, StarTree},
    };

    fn verify(graph: UndirectedSparseGraph, root: usize) {
        let n = graph.vertices_size();
        let (parent, depth) = parent_and_depth(&graph, root);
        let hld = graph.rooted_tree(root).hld();
        assert!(!hld.is_empty());
        assert_eq!(hld.len(), n);
        assert_eq!(hld.root(), root);

        let mut vertex = vec![0; n];
        for v in 0..n {
            vertex[hld.index(v)] = v;
        }
        assert_eq!(hld.rearrange(&(0..n).collect::<Vec<_>>()), vertex);

        let mut head = 0;
        for (i, &v) in vertex.iter().enumerate() {
            if i != 0 && parent[v] != vertex[i - 1] {
                head = i;
            }
            assert_eq!(hld.chain_head(i), head);
        }

        for v in 0..n {
            assert_eq!(hld.vertex(hld.index(v)), v);
            assert_eq!(hld.parent(v), (parent[v] < n).then_some(parent[v]));
            for k in 0..=depth[v] + 1 {
                let mut ancestor = Some(v);
                for _ in 0..k {
                    ancestor = ancestor.and_then(|u| (parent[u] < n).then_some(parent[u]));
                }
                assert_eq!(hld.kth_ancestor(v, k), ancestor);
            }

            let expected: Vec<_> = (0..n)
                .filter(|&u| {
                    let mut u = u;
                    while depth[u] > depth[v] {
                        u = parent[u];
                    }
                    u == v
                })
                .collect();
            let range = hld.subtree_range(v);
            let mut actual: Vec<_> = range.clone().map(|i| vertex[i]).collect();
            actual.sort_unstable();
            assert_eq!(actual, expected);
            assert_eq!(hld.subtree_size(v), range.len());
            let [before, after] = hld.outside_subtree_ranges(v);
            assert!(before.chain(range).chain(after).eq(0..n));
            for u in 0..n {
                assert_eq!(hld.is_ancestor(v, u), expected.contains(&u));
            }
        }

        let mut fold =
            hld.build_fold::<ConcatenateOperation<_>>(&(0..n).map(|v| vec![v]).collect::<Vec<_>>());
        for u in 0..n {
            fold.set(u, vec![u + n]);
            for v in 0..n {
                let expected = tree_path(u, v, &parent, &depth);
                let key = |&w: &usize| if w <= u { w + n } else { w };
                assert_eq!(
                    fold.fold_vertices(u, v),
                    expected.iter().map(key).collect::<Vec<_>>()
                );
                let lca = *expected.iter().min_by_key(|&&v| depth[v]).unwrap();
                assert_eq!(hld.lca(u, v), lca);
                assert_eq!(hld.distance(u, v), expected.len() - 1);
                for k in 0..=expected.len() {
                    assert_eq!(hld.jump(u, v, k), expected.get(k).copied());
                }

                let actual = hld.fold_vertices::<ConcatenateOperation<_>, _, _>(
                    u,
                    v,
                    |l, r| (l..r).map(|i| vertex[i]).collect(),
                    |l, r| (l..r).rev().map(|i| vertex[i]).collect(),
                );
                assert_eq!(actual, expected);

                let ranges = hld.path_vertex_ranges(u, v);
                assert!(ranges.iter().all(|r| !r.is_empty()));
                let mut actual: Vec<_> = ranges.into_iter().flatten().map(|i| vertex[i]).collect();
                actual.sort_unstable();
                let mut expected_unordered = expected.clone();
                expected_unordered.sort_unstable();
                assert_eq!(actual, expected_unordered);

                let expected_edges: Vec<_> =
                    expected.iter().copied().filter(|&v| v != lca).collect();
                assert_eq!(
                    fold.fold_edges(u, v),
                    expected_edges.iter().map(key).collect::<Vec<_>>()
                );
                let actual = hld.fold_edges::<ConcatenateOperation<_>, _, _>(
                    u,
                    v,
                    |l, r| (l..r).map(|i| vertex[i]).collect(),
                    |l, r| (l..r).rev().map(|i| vertex[i]).collect(),
                );
                assert_eq!(actual, expected_edges);

                let ranges = hld.path_edge_ranges(u, v);
                assert!(ranges.iter().all(|r| !r.is_empty()));
                let mut actual: Vec<_> = ranges.into_iter().flatten().map(|i| vertex[i]).collect();
                actual.sort_unstable();
                expected_unordered.retain(|&w| w != lca);
                assert_eq!(actual, expected_unordered);
            }
        }
    }

    #[test]
    fn heavy_light_decomposition_against_naive() {
        let mut rng = Xorshift::default();
        for n in 1..=5 {
            for parents in exhaustive_sequences(0..n, n - 1..=n - 1) {
                if parents.iter().enumerate().all(|(i, &p)| p <= i) {
                    let edges: Vec<_> = parents
                        .into_iter()
                        .enumerate()
                        .map(|(i, p)| (p, i + 1))
                        .collect();
                    for root in 0..n {
                        verify(UndirectedSparseGraph::from_edges(n, edges.clone()), root);
                    }
                }
            }
        }
        for n in 6..=20 {
            let path = rng.random(PathTree(n));
            let mut segments = Vec::new();
            path.rooted_tree(0)
                .hld()
                .path_vertices(0, n - 1, |l, r| segments.push((l, r)));
            assert_eq!(segments, [(0, n)]);
            verify(path, rng.random(0..n));
            verify(rng.random(StarTree(n)), rng.random(0..n));
        }
        for _ in 0..100 {
            let n = rng.random(1..=40);
            verify(rng.random(MixedTree(n)), rng.random(0..n));
        }
    }

    #[test]
    fn dsu_on_tree() {
        use crate::tools::testutil::for_each_subtree;

        for_each_tree(72, |g| {
            let n = g.vertices_size();
            let mut state = 0u128;
            let mut answers = vec![0u128; n];
            for_each_subtree(g, |root, v, sub, _| {
                if v == 0 {
                    answers.fill(0);
                    let mut clears = 0;
                    g.rooted_tree(root).hld().dsu_on_tree(
                        &mut state,
                        |s, u| {
                            assert_eq!(*s >> u & 1, 0);
                            *s |= 1 << u;
                        },
                        |s, u| {
                            assert_eq!(answers[u], 0);
                            answers[u] = *s;
                        },
                        |s, vertices| {
                            clears += 1;
                            for &u in vertices {
                                *s ^= 1 << u;
                            }
                            assert_eq!(*s, 0);
                        },
                    );
                    assert_eq!(state, 0);
                    // Each heavy path ends at a distinct leaf.
                    assert_eq!(
                        clears,
                        answers.iter().filter(|s| s.count_ones() == 1).count()
                    );
                }
                assert_eq!(answers[v], sub.iter().fold(0, |s, &u| s | 1 << u));
            });
        });
    }

    #[test]
    fn partition_point_acc() {
        let mut rng = Xorshift::default();
        for_each_tree(100, |graph| {
            let n = graph.vertices_size();
            let root = rng.random(0..n);
            let (parent, depth) = parent_and_depth(graph, root);
            let hld = graph.rooted_tree(root).hld();
            let mut keys: Vec<_> = (0..n).map(|v| vec![v]).collect();
            let mut fold = hld.build_fold::<ConcatenateOperation<_>>(&keys);
            let weights: Vec<u64> = (0..n).map(|_| rng.random(0..=5)).collect();
            let sums = hld.build_fold::<AdditiveOperation<_>>(&weights);
            for i in 0..n {
                let u = rng.random(0..n);
                if i != 0 {
                    keys[u] = vec![n + i];
                    fold.set(u, keys[u].clone());
                }
                for v in [u, root, rng.random(0..n)] {
                    let vertices = tree_path(u, v, &parent, &depth);
                    let values: Vec<_> = vertices.iter().map(|&x| keys[x][0]).collect();
                    let edges: Vec<_> = vertices
                        .windows(2)
                        .map(|w| keys[if parent[w[0]] == w[1] { w[0] } else { w[1] }][0])
                        .collect();
                    for k in 0..=values.len() {
                        assert_eq!(
                            fold.partition_point_acc_vertices(u, v, |x| values[..k].starts_with(x)),
                            k
                        );
                    }
                    for k in 0..=edges.len() {
                        assert_eq!(
                            fold.partition_point_acc_edges(u, v, |x| edges[..k].starts_with(x)),
                            k
                        );
                    }
                    let limit = rng.random(0..=5 * vertices.len() as u64);
                    let mut sum = 0;
                    let expected = vertices.iter().take_while(|&&x| {
                        sum += weights[x];
                        sum <= limit
                    });
                    assert_eq!(
                        sums.partition_point_acc_vertices(u, v, |&sum| sum <= limit),
                        expected.count()
                    );
                }
            }
        });
    }
}
