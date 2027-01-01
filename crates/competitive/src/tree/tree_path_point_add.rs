use super::{SimdBinaryIndexedTree, SimdFenwickGroup, TreePathIndex, prefetch_block};
use std::num::NonZeroU32;

#[derive(Clone, Copy, Debug)]
pub enum TreePathPointAddQuery<T> {
    Add { v: usize, x: T },
    Fold { u: usize, v: usize },
}

/// Point additions and path sums over an abelian group. For ordered products use TreePathFold.
pub struct TreePathPointAdd<'a, K>
where
    K: SimdFenwickGroup,
{
    tree: &'a TreePathIndex,
    bit: SimdBinaryIndexedTree<K>,
    values: Vec<K::Value>,
}

impl TreePathIndex {
    /// `values` is indexed by vertex, not by DFS index.
    pub fn build_point_add<K>(&self, values: &[K::Key]) -> TreePathPointAdd<'_, K>
    where
        K: SimdFenwickGroup<Key: Copy>,
    {
        let n = self.vertices_size();
        assert_eq!(values.len(), n);
        let mut diff = vec![K::unit(); n + 1];
        let mut current = vec![K::unit(); n];
        for (v, &x) in values.iter().enumerate() {
            let range = self.subtree_range(v);
            let (l, r) = (range.start, range.end);
            let x = K::encode(x);
            current[l] = x;
            diff[l] = K::combine(diff[l], x);
            diff[r] = K::combine(diff[r], K::inverse(x));
        }
        TreePathPointAdd {
            tree: self,
            bit: SimdBinaryIndexedTree::from_values(diff.into_iter()),
            values: current,
        }
    }
}

impl<K> TreePathPointAdd<'_, K>
where
    K: SimdFenwickGroup,
{
    pub fn update(&mut self, v: usize, value: K::Key) {
        let range = self.tree.subtree_range(v);
        self.add(range.start, range.end, value);
    }

    pub fn fold_vertices(&self, u: usize, v: usize) -> K::Output {
        let (a, b, w) = self.tree.path_indices(u, v);
        self.fold(a, b, w)
    }

    /// As in `fold_vertices`, for edges stored at their deeper endpoints.
    pub fn fold_edges(&self, u: usize, v: usize) -> K::Output {
        let (a, b, w) = self.tree.path_indices(u, v);
        K::decode(self.fold_edge_values(a, b, w))
    }

    /// Applies the queries in order and returns the fold results. Faster than
    /// separate calls when all queries are known in advance.
    pub fn fold_batch(
        &mut self,
        queries: impl IntoIterator<Item = TreePathPointAddQuery<K::Key>>,
    ) -> Vec<K::Output>
    where
        K::Key: Copy,
    {
        enum Op<T> {
            // A subtree is nonempty, so zero is available for the discriminant.
            Add(u32, NonZeroU32, T),
            Fold(u32, u32, u32),
        }
        let ops: Vec<_> = queries
            .into_iter()
            .map(|query| match query {
                TreePathPointAddQuery::Add { v, x } => {
                    let r = self.tree.subtree_range(v);
                    Op::Add(r.start as u32, NonZeroU32::new(r.end as u32).unwrap(), x)
                }
                TreePathPointAddQuery::Fold { u, v } => {
                    let (a, b, w) = self.tree.path_indices(u, v);
                    Op::Fold(a as u32, b as u32, w as u32)
                }
            })
            .collect();
        let mut answers = Vec::with_capacity(ops.len());
        for (i, op) in ops.iter().enumerate() {
            if let Some(next) = ops.get(i + 4) {
                let (a, b, w) = match *next {
                    Op::Add(l, r, _) => (l, r.get(), l),
                    Op::Fold(a, b, w) => (a, b, w),
                };
                self.bit.prefetch(a as usize);
                self.bit.prefetch(b as usize);
                prefetch_block(&self.values[w as usize]);
            }
            match *op {
                Op::Add(l, r, x) => self.add(l as usize, r.get() as usize, x),
                Op::Fold(a, b, w) => answers.push(self.fold(a as usize, b as usize, w as usize)),
            }
        }
        answers
    }

    fn add(&mut self, l: usize, r: usize, value: K::Key) {
        let value = K::encode(value);
        self.bit.update_inverse_pair(l, r, value);
        self.values[l] = K::combine(self.values[l], value);
    }

    fn fold(&self, a: usize, b: usize, w: usize) -> K::Output {
        K::decode(K::combine(self.fold_edge_values(a, b, w), self.values[w]))
    }

    fn fold_edge_values(&self, a: usize, b: usize, w: usize) -> K::Value {
        let [x, y, prefix] = self.bit.accumulate_values([a, b, w]);
        let endpoints = K::combine(x, y);
        let shared = K::combine(prefix, prefix);
        K::combine(endpoints, K::inverse(shared))
    }
}

#[cfg(test)]
mod tests {
    use super::TreePathPointAddQuery::{Add, Fold};
    use crate::{
        data_structure::SimdAddI64,
        tools::{
            Xorshift,
            testutil::{for_each_tree, parent_and_depth, tree_path},
        },
    };
    use std::num::Wrapping;

    #[test]
    fn point_add_path_sum() {
        let mut rng = Xorshift::default();
        for_each_tree(256, |graph| {
            let n = graph.vertices_size();
            let root = rng.random(0..n);
            let (parent, depth) = parent_and_depth(graph, root);
            let tree = graph.rooted_tree(root).tree_path_index();
            let mut a: Vec<_> = (1..=n as i64).map(Wrapping).collect();
            let mut f = tree.build_point_add::<SimdAddI64>(&a);
            assert_eq!(f.fold_vertices(root, root), a[root]);
            assert!(f.fold_batch([]).is_empty());
            for i in 0..n {
                let u = if i == 0 { root } else { rng.random(0..n) };
                let v = if i == 0 { u } else { rng.random(0..n) };
                let sum = |a: &[Wrapping<i64>]| {
                    tree_path(u, v, &parent, &depth)
                        .into_iter()
                        .map(|w| a[w])
                        .sum::<Wrapping<i64>>()
                };
                let x = Wrapping(rng.random(-100i64..=100));
                f.update(u, x);
                a[u] += x;
                assert_eq!(f.fold_vertices(u, v), sum(&a));
                let path = tree_path(u, v, &parent, &depth);
                let lca = *path.iter().min_by_key(|&&w| depth[w]).unwrap();
                assert_eq!(f.fold_edges(u, v), sum(&a) - a[lca]);
                let before = sum(&a);
                let mut queries = vec![
                    Fold { u, v },
                    Add {
                        v: u,
                        x: Wrapping(-2),
                    },
                    Fold { u: v, v: u },
                ];
                let mut expected = vec![before, before - Wrapping(2)];
                a[u] -= Wrapping(2);
                for _ in 0..4 {
                    let w = rng.random(0..n);
                    let x = Wrapping(rng.random(-100i64..=100));
                    queries.push(Add { v: w, x });
                    a[w] += x;
                    queries.push(Fold { u, v });
                    expected.push(sum(&a));
                }
                queries.push(Add { v, x: Wrapping(3) });
                a[v] += Wrapping(3);
                assert_eq!(f.fold_batch(queries), expected);
                assert_eq!(f.fold_vertices(v, v), a[v]);
            }
        });
    }
}
