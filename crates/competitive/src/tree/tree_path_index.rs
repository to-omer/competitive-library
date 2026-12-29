use super::{DfsPreorder, RangeMinimumQuery, RootedTree};
use std::ops::Range;

/// Preorder positions and LCA for path queries over groups.
/// For LCA and distance alone use `RootedTree::lca`. Use
/// HeavyLightDecomposition for monoids without inverses.
#[derive(Clone, Debug)]
pub struct TreePathIndex {
    dfs: DfsPreorder,
    parent: RangeMinimumQuery<u32, 64>,
}

impl<E> RootedTree<E> {
    pub fn tree_path_index(&self) -> TreePathIndex {
        let n = self.vertices_size();
        let dfs = self.dfs_preorder();
        let mut parent = vec![n as u32; n];
        for (v, p) in self.bottom_up() {
            parent[dfs.dfs_index(v)] = dfs.dfs_index(p) as u32;
        }
        TreePathIndex {
            dfs,
            parent: RangeMinimumQuery::with_block_size(parent),
        }
    }
}

impl TreePathIndex {
    pub fn vertices_size(&self) -> usize {
        self.parent.as_slice().len()
    }

    pub fn dfs_index(&self, v: usize) -> usize {
        self.dfs.dfs_index(v)
    }

    pub fn subtree_range(&self, v: usize) -> Range<usize> {
        self.dfs.subtree_range(v)
    }

    /// Returns the parent's preorder index, or None for the root.
    pub fn parent_index(&self, index: usize) -> Option<usize> {
        (index != 0).then(|| self.parent.as_slice()[index] as usize)
    }

    /// Returns preorder indices of u, v and their lowest common ancestor.
    pub fn path_indices(&self, u: usize, v: usize) -> (usize, usize, usize) {
        let left = self.dfs.subtree_range(u);
        let right = self.dfs.subtree_range(v);
        let (a, b) = (left.start, right.start);
        let (lo, hi) = (a.min(b), a.max(b));
        // Intersecting subtrees are nested, with the ancestor first.
        let w = if hi < left.end.min(right.end) {
            lo
        } else {
            self.parent.fold(lo + 1, hi + 1) as usize
        };
        (a, b, w)
    }
}

#[cfg(test)]
mod tests {
    use crate::tools::{
        Xorshift,
        testutil::{for_each_tree, parent_and_depth, tree_path},
    };

    #[test]
    fn tree_path_index() {
        let mut rng = Xorshift::default();
        for_each_tree(256, |graph| {
            let n = graph.vertices_size();
            let root = rng.random(0..n);
            let (parent, depth) = parent_and_depth(graph, root);
            let tree = graph.rooted_tree(root);
            let dfs = tree.dfs_preorder();
            let index = tree.tree_path_index();
            assert_eq!(index.vertices_size(), n);
            for u in 0..n {
                assert_eq!(index.dfs_index(u), dfs.dfs_index(u));
                assert_eq!(index.subtree_range(u), dfs.subtree_range(u));
                assert_eq!(
                    index.parent_index(dfs.dfs_index(u)),
                    (u != root).then(|| dfs.dfs_index(parent[u]))
                );
                for v in [u, root, rng.random(0..n)] {
                    let vertices = tree_path(u, v, &parent, &depth);
                    let w = *vertices.iter().min_by_key(|&&w| depth[w]).unwrap();
                    assert_eq!(
                        index.path_indices(u, v),
                        (dfs.dfs_index(u), dfs.dfs_index(v), dfs.dfs_index(w))
                    );
                }
            }
        });
    }
}
