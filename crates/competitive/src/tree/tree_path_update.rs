use super::{SimdBinaryIndexedTree, SimdFenwickGroup, TreePathIndex};

/// Path additions and vertex access over an abelian group. For other actions use HeavyLightPathUpdate.
pub struct TreePathUpdate<'a, K>
where
    K: SimdFenwickGroup,
{
    tree: &'a TreePathIndex,
    // The sum over a subtree is the value at its root.
    bit: SimdBinaryIndexedTree<K>,
}

impl TreePathIndex {
    /// `values` is indexed by vertex, not by DFS index.
    pub fn build_update<K>(&self, values: &[K::Key]) -> TreePathUpdate<'_, K>
    where
        K: SimdFenwickGroup<Key: Copy>,
    {
        assert_eq!(values.len(), self.vertices_size());
        let mut diff = vec![K::unit(); values.len()];
        for (v, &x) in values.iter().enumerate() {
            let i = self.dfs_index(v);
            let x = K::encode(x);
            diff[i] = K::combine(diff[i], x);
            if let Some(p) = self.parent_index(i) {
                diff[p] = K::combine(diff[p], K::inverse(x));
            }
        }
        TreePathUpdate {
            tree: self,
            bit: SimdBinaryIndexedTree::from_values(diff.into_iter()),
        }
    }
}

impl<K> TreePathUpdate<'_, K>
where
    K: SimdFenwickGroup,
{
    pub fn get(&self, v: usize) -> K::Output {
        let range = self.tree.subtree_range(v);
        self.bit.fold(range.start, range.end)
    }

    pub fn update_vertices(&mut self, u: usize, v: usize, value: K::Key) {
        let (a, b, w) = self.tree.path_indices(u, v);
        self.update(a, b, w, self.tree.parent_index(w), value);
    }

    /// As in `update_vertices`, for edges stored at their deeper endpoints.
    pub fn update_edges(&mut self, u: usize, v: usize, value: K::Key) {
        let (a, b, w) = self.tree.path_indices(u, v);
        self.update(a, b, w, Some(w), value);
    }

    fn update(&mut self, a: usize, b: usize, w: usize, top: Option<usize>, value: K::Key) {
        let value = K::encode(value);
        let inverse = K::inverse(value);
        self.bit.update_value(a, value);
        self.bit.update_value(b, value);
        self.bit.update_value(w, inverse);
        if let Some(top) = top {
            self.bit.update_value(top, inverse);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        data_structure::SimdAddI64,
        tools::{
            Xorshift,
            testutil::{for_each_tree, parent_and_depth, tree_path},
        },
    };
    use std::num::Wrapping;

    #[test]
    fn path_add_point_get() {
        let mut rng = Xorshift::default();
        for_each_tree(256, |graph| {
            let n = graph.vertices_size();
            let root = rng.random(0..n);
            let (parent, depth) = parent_and_depth(graph, root);
            let tree = graph.rooted_tree(root).tree_path_index();
            let mut a: Vec<_> = (0..n)
                .map(|_| Wrapping(rng.random(-100i64..=100)))
                .collect();
            let mut f = tree.build_update::<SimdAddI64>(&a);
            for (v, &x) in a.iter().enumerate() {
                assert_eq!(f.get(v), x);
            }
            for i in 0..2 * n {
                let u = if i == 0 { root } else { rng.random(0..n) };
                let v = if i == 0 { u } else { rng.random(0..n) };
                let x = Wrapping(rng.random(-100i64..=100));
                let mut path = tree_path(u, v, &parent, &depth);
                if i % 2 == 0 {
                    f.update_vertices(u, v, x);
                } else {
                    f.update_edges(u, v, x);
                    let lca = *path.iter().min_by_key(|&&w| depth[w]).unwrap();
                    path.retain(|&w| w != lca);
                }
                for w in path {
                    a[w] += x;
                }
                for w in [u, v, root, rng.random(0..n)] {
                    assert_eq!(f.get(w), a[w]);
                }
            }
        });
    }
}
