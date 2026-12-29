use super::{BitSet, DaryBitSet, LowestCommonAncestor};

/// Maintains the active vertices and their LCAs in original vertex IDs.
/// Uses O(n) space. Updates, parent lookups and iteration per vertex take
/// O(log₆₄ n). Use AuxiliaryTree for compact numbering.
pub struct DynamicAuxiliaryTree<'a> {
    lca: &'a LowestCommonAncestor,
    active: BitSet,
    nodes: DaryBitSet,
    entries: Vec<(u32, u32)>,
    len: usize,
}

impl LowestCommonAncestor {
    pub fn dynamic_auxiliary_tree(&self) -> DynamicAuxiliaryTree<'_> {
        let n = self.vertices_size();
        DynamicAuxiliaryTree {
            lca: self,
            active: BitSet::new(n),
            nodes: DaryBitSet::new(n),
            entries: vec![(0, 0); n],
            len: 0,
        }
    }
}

impl DynamicAuxiliaryTree<'_> {
    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn is_active(&self, v: usize) -> bool {
        self.active.get(v)
    }

    /// Yields retained vertices in preorder, including inactive branching points.
    pub fn vertices(&self) -> impl DoubleEndedIterator<Item = usize> + '_ {
        Vertices {
            tree: self,
            range: 0..self.nodes.len(),
        }
    }

    /// Parent of a retained vertex, or `None` at the root.
    pub fn parent(&self, v: usize) -> Option<usize> {
        let i = self.nodes.prev_one(self.lca.dfs_index(v))?;
        Some(self.lca.lca(self.entries[i].0 as usize, v))
    }

    pub fn set(&mut self, v: usize, active: bool) {
        if active == self.is_active(v) {
            return;
        }
        self.active.set(v, active);
        self.adjust(v, active);
        let i = self.lca.dfs_index(v);
        let left = self.nodes.prev_one(i).map(|j| self.entries[j].0 as usize);
        let right = self
            .nodes
            .next_one(i + 1)
            .map(|j| self.entries[j].0 as usize);
        // A retained neighbor can stand in for an active descendant: the deepest
        // LCA with v is unchanged. The other LCA cancels with that of the old pair.
        let branch = [left, right]
            .into_iter()
            .flatten()
            .map(|u| self.lca.lca(u, v))
            .max_by_key(|&p| self.lca.dfs_index(p));
        if let Some(p) = branch {
            self.adjust(p, active);
        }
    }

    fn adjust(&mut self, v: usize, add: bool) {
        let i = self.lca.dfs_index(v);
        // Count the vertex itself and the adjacent active pairs with this LCA.
        let (id, count) = &mut self.entries[i];
        if add {
            *count += 1;
            if *count == 1 {
                *id = v as u32;
                self.nodes.set(i, true);
                self.len += 1;
            }
        } else {
            *count -= 1;
            if *count == 0 {
                self.nodes.set(i, false);
                self.len -= 1;
            }
        }
    }
}

struct Vertices<'a> {
    tree: &'a DynamicAuxiliaryTree<'a>,
    range: std::ops::Range<usize>,
}

impl Iterator for Vertices<'_> {
    type Item = usize;

    fn next(&mut self) -> Option<usize> {
        let i = self.tree.nodes.next_one(self.range.start)?;
        if i >= self.range.end {
            return None;
        }
        self.range.start = i + 1;
        Some(self.tree.entries[i].0 as usize)
    }
}

impl DoubleEndedIterator for Vertices<'_> {
    fn next_back(&mut self) -> Option<usize> {
        let i = self.tree.nodes.prev_one(self.range.end)?;
        if i < self.range.start {
            return None;
        }
        self.range.end = i;
        Some(self.tree.entries[i].0 as usize)
    }
}
