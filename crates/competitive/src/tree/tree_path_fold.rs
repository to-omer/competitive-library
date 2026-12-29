use super::{DarySegmentGroup, DarySegmentTree, TreePathIndex};

#[derive(Clone, Copy, Debug)]
pub enum TreePathFoldQuery<T> {
    Set { v: usize, x: T },
    Fold { u: usize, v: usize },
}

/// Ordered path products with point assignment. Uses two Euler sequences for
/// groups. HeavyLightPathFold also handles noninvertible values and is faster on
/// small trees with few operations.
pub struct TreePathFold<'a, K>
where
    K: DarySegmentGroup,
{
    tree: &'a TreePathIndex,
    enter: Vec<u32>,
    down: DarySegmentTree<K>,
    up: DarySegmentTree<K>,
}

impl TreePathIndex {
    /// `values` is indexed by vertex, not by DFS index.
    pub fn build_fold<K>(&self, values: &[K::Key]) -> TreePathFold<'_, K>
    where
        K: DarySegmentGroup<Key: Copy>,
    {
        let n = self.vertices_size();
        assert_eq!(values.len(), n);
        let mut enter = vec![0u32; n];
        // An entry has index 2 * preorder - depth.
        for i in 1..n {
            let p = self.parent_index(i).unwrap();
            enter[i] = enter[p] + 2 * (i - p) as u32 - 1;
        }
        // No path query reads the return trip from the last vertex to the root.
        let mut events = vec![K::unit(); enter[n - 1] as usize + 1];
        for (v, &x) in values.iter().enumerate() {
            let r = self.subtree_range(v);
            let l = enter[r.start] as usize;
            let value = K::encode(x);
            events[l] = value;
            if let Some(exit) = events.get_mut(l + 2 * r.len() - 1) {
                *exit = K::inverse(value);
            }
        }
        let down = DarySegmentTree::from_values(events.iter().copied());
        let up = DarySegmentTree::from_values(events.into_iter().map(K::inverse));
        TreePathFold {
            tree: self,
            enter,
            down,
            up,
        }
    }
}

impl<K> TreePathFold<'_, K>
where
    K: DarySegmentGroup,
{
    pub fn set(&mut self, v: usize, value: K::Key) {
        let (l, r) = self.events(v);
        self.replace(l, r, value);
    }

    pub fn fold_vertices(&self, u: usize, v: usize) -> K::Output {
        let (a, b, w) = self.path(u, v);
        self.fold(a, b, w, w)
    }

    /// As in `fold_vertices`, for edges stored at their deeper endpoints.
    pub fn fold_edges(&self, u: usize, v: usize) -> K::Output {
        let (a, b, w) = self.path(u, v);
        self.fold(a, b, w, w + 1)
    }

    /// Applies the queries in order and returns the fold results. Faster than
    /// separate calls when all queries are known in advance.
    pub fn fold_batch(
        &mut self,
        queries: impl IntoIterator<Item = TreePathFoldQuery<K::Key>>,
    ) -> Vec<K::Output>
    where
        K::Key: Copy,
    {
        enum Op<T> {
            Set(u32, u32, T),
            Fold(u32, u32, u32),
        }
        let ops: Vec<_> = queries
            .into_iter()
            .map(|query| match query {
                TreePathFoldQuery::Set { v, x } => {
                    let (l, r) = self.events(v);
                    Op::Set(l, r, x)
                }
                TreePathFoldQuery::Fold { u, v } => {
                    let (a, b, w) = self.path(u, v);
                    Op::Fold(a, b, w)
                }
            })
            .collect();
        let mut answers = Vec::with_capacity(ops.len());
        for (i, op) in ops.iter().enumerate() {
            if let Some(next) = ops.get(i + 4) {
                let (a, b, c, d) = match *next {
                    Op::Set(l, r, _) => (l, r, l, r),
                    Op::Fold(a, b, w) => (a, w, b, w),
                };
                self.up.prefetch(a as usize);
                self.up.prefetch(b as usize);
                self.down.prefetch(c as usize);
                self.down.prefetch(d as usize);
            }
            match *op {
                Op::Set(l, r, x) => self.replace(l, r, x),
                Op::Fold(a, b, w) => answers.push(self.fold(a, b, w, w)),
            }
        }
        answers
    }

    fn events(&self, v: usize) -> (u32, u32) {
        let range = self.tree.subtree_range(v);
        let l = self.enter[range.start];
        (
            l,
            (l + 2 * range.len() as u32 - 1).min(self.down.len() as u32),
        )
    }

    fn path(&self, u: usize, v: usize) -> (u32, u32, u32) {
        let (a, b, w) = self.tree.path_indices(u, v);
        (self.enter[a], self.enter[b], self.enter[w])
    }

    fn replace(&mut self, l: u32, r: u32, key: K::Key) {
        let value = K::encode(key);
        self.down.set_inverse_pair(l as usize, r as usize, value);
        self.up
            .set_inverse_pair(l as usize, r as usize, K::inverse(value));
    }

    fn fold(&self, a: u32, b: u32, w: u32, top: u32) -> K::Output {
        // Complete subtrees cancel. Inversion reverses the upward segment, which starts at
        // the LCA for vertices and after it for edges.
        let up = self.up.fold_by_prefix_value(top as usize..a as usize + 1);
        let down = self
            .down
            .fold_by_prefix_value(w as usize + 1..b as usize + 1);
        K::decode(K::combine(K::inverse(up), down))
    }
}

#[cfg(test)]
mod tests {
    use super::TreePathFoldQuery::{Fold, Set};
    use crate::{
        data_structure::{DaryInvertibleCompositeKernel, InvertibleAffine},
        num::mint_basic::MInt998244353 as M,
        tools::{
            Xorshift,
            testutil::{for_each_tree, parent_and_depth, tree_path},
        },
    };

    #[test]
    fn path_fold() {
        let mut rng = Xorshift::default();
        for_each_tree(256, |graph| {
            let n = graph.vertices_size();
            let root = rng.random(0..n);
            let (parent, depth) = parent_and_depth(graph, root);
            let tree = graph.rooted_tree(root).tree_path_index();
            let mut a: Vec<_> = (0..n).map(|v| (M::from(v + 2), M::new(1))).collect();
            let mut keys: Vec<_> = a
                .iter()
                .map(|&(k, b)| InvertibleAffine::new(k, b))
                .collect();
            InvertibleAffine::prepare(&mut keys);
            let mut f = tree.build_fold::<DaryInvertibleCompositeKernel>(&keys);
            let eval = |a: &[(M, M)], u, v, x| {
                tree_path(u, v, &parent, &depth)
                    .into_iter()
                    .fold(x, |x, w| a[w].0 * x + a[w].1)
            };
            assert!(f.fold_batch([]).is_empty());
            for (u, v) in [(0, n - 1), (n - 1, 0)] {
                let x = M::new(3);
                assert_eq!(f.fold_vertices(u, v).apply(x), eval(&a, u, v, x));
            }
            for i in 0..n {
                let u = if i == 0 { root } else { rng.random(0..n) };
                let v = if i == 0 { u } else { rng.random(0..n) };
                let x = M::from(i + 1);
                let (k, b) = (M::from(rng.random(1..=n)), M::from(rng.random(0..n)));
                a[u] = (k, b);
                f.set(u, InvertibleAffine::new(k, b));
                assert_eq!(f.fold_vertices(u, v).apply(x), eval(&a, u, v, x));
                let path = tree_path(u, v, &parent, &depth);
                let lca = *path.iter().min_by_key(|&&w| depth[w]).unwrap();
                let expected = path
                    .iter()
                    .filter(|&&w| w != lca)
                    .fold(x, |x, &w| a[w].0 * x + a[w].1);
                assert_eq!(f.fold_edges(u, v).apply(x), expected);
                let mut queries = vec![Fold { u, v }];
                let mut expected = vec![eval(&a, u, v, x)];
                for (l, r) in [(u, v), (v, u)] {
                    let w = rng.random(0..n);
                    let (k, b) = (M::from(rng.random(1..=n)), M::from(rng.random(0..n)));
                    a[w] = (k, b);
                    queries.push(Set {
                        v: w,
                        x: InvertibleAffine::new(k, b),
                    });
                    queries.push(Fold { u: l, v: r });
                    expected.push(eval(&a, l, r, x));
                }
                a[v] = (M::new(5), M::from(i + 3));
                queries.push(Set {
                    v,
                    x: InvertibleAffine::new(a[v].0, a[v].1),
                });
                let answers = f.fold_batch(queries);
                assert_eq!(answers.len(), expected.len());
                for (answer, y) in answers.into_iter().zip(expected) {
                    assert_eq!(answer.apply(x), y);
                }
                assert_eq!(f.fold_vertices(v, v).apply(x), a[v].0 * x + a[v].1);
            }
        });
    }
}
