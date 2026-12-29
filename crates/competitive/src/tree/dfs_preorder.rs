use super::{RootedTree, prefetch_block};
use std::{ops::Range, sync::OnceLock};

/// Use for subtree ranges alone, EulerTour for entry/exit events and HeavyLightDecomposition for path ranges.
#[derive(Clone, Debug)]
pub struct DfsPreorder {
    ranges: Vec<(u32, u32)>,
    order: OnceLock<Vec<usize>>,
}

impl<E> RootedTree<E> {
    pub fn dfs_preorder(&self) -> DfsPreorder {
        let n = self.vertices_size();
        let mut ranges = vec![(1u32, 0); n];
        for (v, p) in self.bottom_up() {
            ranges[p].0 += ranges[v].0;
        }
        ranges[self.root()].1 = n as u32;
        // Children take space from the right. The remaining slot belongs to the parent.
        for (v, p) in self.bottom_up().rev() {
            let r = ranges[p].0;
            ranges[p].0 -= ranges[v].0;
            ranges[v] = (r, r);
        }
        for range in &mut ranges {
            range.0 -= 1;
        }
        DfsPreorder {
            ranges,
            order: OnceLock::new(),
        }
    }
}

impl DfsPreorder {
    /// Builds the inverse permutation only on the first call to this or `children`.
    pub fn dfs_order(&self) -> &[usize] {
        self.order.get_or_init(|| {
            let mut order = vec![0; self.ranges.len()];
            for (v, &(i, _)) in self.ranges.iter().enumerate() {
                order[i as usize] = v;
            }
            order
        })
    }

    pub fn dfs_index(&self, v: usize) -> usize {
        self.ranges[v].0 as usize
    }

    /// Reorders values indexed by vertex into DFS order.
    pub fn rearrange<T>(&self, values: &[T]) -> Vec<T>
    where
        T: Clone,
    {
        assert_eq!(values.len(), self.ranges.len());
        let mut result = values.to_vec();
        for (value, &(i, _)) in values.iter().zip(&self.ranges) {
            result[i as usize] = value.clone();
        }
        result
    }

    pub fn subtree_range(&self, v: usize) -> Range<usize> {
        self.dfs_index(v)..self.ranges[v].1 as usize
    }

    /// Possibly empty DFS-index ranges before and after the subtree of `v`.
    pub fn outside_subtree_ranges(&self, v: usize) -> [Range<usize>; 2] {
        let range = self.subtree_range(v);
        [0..range.start, range.end..self.ranges.len()]
    }

    pub fn subtree_size(&self, v: usize) -> usize {
        self.subtree_range(v).len()
    }

    /// Uses the inverse permutation from `dfs_order`. For edge IDs, build
    /// a directed `sparse_graph` from the tree and iterate over its neighbors.
    pub fn children(&self, v: usize) -> impl Iterator<Item = usize> + '_ {
        let order = self.dfs_order();
        let mut i = self.dfs_index(v) + 1;
        std::iter::from_fn(move || {
            if i == self.ranges[v].1 as usize {
                return None;
            }
            let child = order[i];
            i = self.ranges[child].1 as usize;
            Some(child)
        })
    }

    /// Prefetches the interval for a later subtree query.
    pub fn prefetch(&self, v: usize) {
        prefetch_block(&self.ranges[v]);
    }
}

#[cfg(test)]
mod tests {
    use crate::tools::{Xorshift, testutil::for_each_tree};

    #[test]
    fn dfs_preorder() {
        let mut rng = Xorshift::default();
        for_each_tree(200, |graph| {
            let n = graph.vertices_size();
            for root in [0, n - 1, rng.random(0..n)] {
                let tree = graph.rooted_tree(root);
                let parent = tree.parents();
                let size: Vec<usize> = tree.subtree_sizes();
                let mut children = vec![Vec::new(); n];
                for (v, p) in tree.bottom_up() {
                    children[p].push(v);
                }
                let dfs = tree.dfs_preorder();
                assert_eq!(dfs.subtree_range(root), 0..n);
                assert_eq!(dfs.rearrange(&(0..n).collect::<Vec<_>>()), dfs.dfs_order());
                for v in 0..n {
                    let range = dfs.subtree_range(v);
                    assert_eq!(range.start, dfs.dfs_index(v));
                    assert_eq!(range.len(), size[v]);
                    assert_eq!(dfs.subtree_size(v), size[v]);
                    let [before, after] = dfs.outside_subtree_ranges(v);
                    assert!(before.chain(range.clone()).chain(after).eq(0..n));
                    if v != root {
                        let outer = dfs.subtree_range(parent[v]);
                        assert!(outer.start < range.start && range.end <= outer.end);
                    }
                    let mut actual: Vec<_> = dfs.children(v).collect();
                    actual.sort_unstable();
                    children[v].sort_unstable();
                    assert_eq!(actual, children[v]);
                    assert_eq!(dfs.dfs_order()[range.start], v);
                }
            }
        });
    }
}
