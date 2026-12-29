use super::{LowestCommonAncestor, RootedTree, SliceSortExt};

/// Compressed tree of a vertex set and its LCAs, children numbered before parents.
/// Reuse the buffers for independent sets. For individual toggles use DynamicAuxiliaryTree.
pub struct AuxiliaryTree<'a, E> {
    tree: &'a RootedTree<E>,
    lca: Option<LowestCommonAncestor>,
    nodes: Vec<(u32, u32)>,
}

impl<E> RootedTree<E> {
    pub fn auxiliary_tree(&self) -> AuxiliaryTree<'_, E> {
        AuxiliaryTree {
            tree: self,
            lca: (self.vertices_size() > u32::BITS as usize).then(|| self.lca()),
            nodes: Vec::new(),
        }
    }
}

impl<E> AuxiliaryTree<'_, E> {
    /// Replaces the tree, ignoring duplicate vertices. The last node is the root.
    pub fn build(&mut self, vertices: &[usize]) {
        let Some(lca) = &self.lca else {
            self.build_small(vertices);
            return;
        };
        // The result has at most 2k - 1 nodes. Finished nodes grow from the
        // left and the stack of open ancestors grows from the right.
        let limit = self.tree.vertices_size().min(2 * vertices.len());
        self.nodes.resize(limit + vertices.len(), (0, 0));
        let (nodes, keys) = self.nodes.split_at_mut(limit);
        for (slot, &v) in keys.iter_mut().zip(vertices) {
            *slot = (lca.dfs_index(v) as u32, v as u32);
        }
        keys.radix_sort_by_key(|k| k.0);
        let mut top = limit;
        let mut len = 0;
        for &(_, v) in keys.iter() {
            if let Some(&(u, _)) = nodes.get(top) {
                if u == v {
                    continue;
                }
                let w = lca.lca(u as usize, v as usize);
                let pos = lca.dfs_index(w);
                while nodes[top].0 as usize != w {
                    Self::finish(nodes, top, len);
                    if nodes
                        .get(top + 1)
                        .is_none_or(|&(p, _)| lca.dfs_index(p as usize) < pos)
                    {
                        nodes[top] = (w as u32, !0);
                    } else {
                        top += 1;
                    }
                    nodes[len].1 = std::mem::replace(&mut nodes[top].1, len as u32);
                    len += 1;
                }
            }
            top -= 1;
            nodes[top] = (v, !0);
        }
        while top < limit {
            Self::finish(nodes, top, len);
            top += 1;
            if let Some(parent) = nodes.get_mut(top) {
                nodes[len].1 = std::mem::replace(&mut parent.1, len as u32);
            }
            len += 1;
        }
        self.nodes.truncate(len);
    }

    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// Original vertex of compressed node i.
    pub fn vertex(&self, i: usize) -> usize {
        self.nodes[i].0 as usize
    }

    /// Compressed index of the parent.
    pub fn parent(&self, i: usize) -> Option<usize> {
        let p = self.nodes[i].1;
        (p != !0).then_some(p as usize)
    }

    fn build_small(&mut self, vertices: &[usize]) {
        let mut keep = vertices.iter().fold(0u32, |mask, &v| mask | (1 << v));
        // A second nonempty child makes its parent a required LCA.
        let mut seen = 0u32;
        for (v, p) in self.tree.bottom_up() {
            if (keep | seen) >> v & 1 != 0 {
                let bit = 1 << p;
                keep |= seen & bit;
                seen |= bit;
            }
        }
        let mut i = keep.count_ones() as usize;
        self.nodes.resize(i, (0, 0));
        let mut nearest = [!0u32; u32::BITS as usize];
        let root = self.tree.root();
        for (v, p) in std::iter::once((root, root)).chain(self.tree.bottom_up().rev()) {
            if keep >> v & 1 != 0 {
                i -= 1;
                self.nodes[i] = (v as u32, nearest[p]);
                nearest[v] = i as u32;
            } else {
                nearest[v] = nearest[p];
            }
        }
    }

    fn finish(nodes: &mut [(u32, u32)], top: usize, i: usize) {
        let (v, mut child) = nodes[top];
        // Until the parent receives its index, siblings form a linked list.
        while child != !0 {
            child = std::mem::replace(&mut nodes[child as usize].1, i as u32);
        }
        nodes[i] = (v, !0);
    }
}

#[cfg(test)]
mod tests {
    use crate::tools::{Xorshift, testutil::for_each_tree};

    #[test]
    fn auxiliary_tree() {
        let mut rng = Xorshift::default();
        for_each_tree(64, |g| {
            let n = g.vertices_size();
            let tree = g.rooted_tree(rng.random(0..n));
            let parent = tree.parents();
            let lca = tree.lca();
            assert_eq!(lca.vertices_size(), n);
            let size: Vec<usize> = tree.subtree_sizes();
            let mut order: Vec<_> = (0..n).map(|v| lca.dfs_index(v)).collect();
            assert_eq!(order[tree.root()], 0);
            for (v, p) in tree.bottom_up() {
                assert!(order[p] < order[v]);
                assert!(order[v] + size[v] <= order[p] + size[p]);
            }
            order.sort_unstable();
            assert!(order.into_iter().eq(0..n));
            let mut aux = tree.auxiliary_tree();
            aux.build(&[]);
            assert!(aux.is_empty());
            let mut dynamic = lca.dynamic_auxiliary_tree();
            let mut active = vec![false; n];
            for step in 0..=4 * n {
                let v = if step < n || step >= 3 * n {
                    step % n
                } else {
                    rng.random(0..n)
                };
                active[v] = step < n || (step < 3 * n && !active[v]);
                dynamic.set(v, active[v]);
                assert_eq!(dynamic.is_active(v), active[v]);
                dynamic.set(v, active[v]);
                let mut marked: Vec<_> = (0..n).rev().filter(|&u| active[u]).collect();
                if step == 0 || step + 1 == n {
                    aux = tree.auxiliary_tree();
                } else if step >= n {
                    marked.extend_from_within(..);
                }
                aux.build(&marked);
                let mut used = vec![false; n];
                for &u in &marked {
                    let mut v = u;
                    while v != !0 && !used[v] {
                        used[v] = true;
                        v = parent[v];
                    }
                }
                let mut branches = vec![0; n];
                for (v, &p) in parent.iter().enumerate() {
                    if p != !0 && used[v] {
                        branches[p] += 1;
                    }
                }
                let retained = |u: usize| active[u] || branches[u] >= 2;
                let mut expected: Vec<_> = (0..n).filter(|&u| retained(u)).collect();
                let mut actual: Vec<_> = (0..aux.len()).map(|i| aux.vertex(i)).collect();
                actual.sort_unstable();
                assert_eq!(actual, expected);
                assert_eq!(aux.is_empty(), expected.is_empty());
                expected.sort_by_key(|&u| lca.dfs_index(u));
                assert!(dynamic.vertices().eq(expected.iter().copied()));
                let mut vertices = dynamic.vertices();
                let mut ends = expected.iter().copied();
                while let Some(u) = ends.next_back() {
                    assert_eq!(vertices.next_back(), Some(u));
                    assert_eq!(vertices.next(), ends.next());
                }
                assert_eq!(vertices.next_back(), None);
                assert_eq!(vertices.next(), None);
                assert_eq!(dynamic.len(), expected.len());
                assert_eq!(dynamic.is_empty(), expected.is_empty());
                for i in 0..aux.len() {
                    let u = aux.vertex(i);
                    let mut p = parent[u];
                    while p != !0 && !retained(p) {
                        p = parent[p];
                    }
                    let want = (p != !0).then_some(p);
                    assert!(aux.parent(i).is_none_or(|j| j > i));
                    assert_eq!(aux.parent(i).map(|j| aux.vertex(j)), want);
                    assert_eq!(dynamic.parent(u), want);
                    assert_eq!(dynamic.is_active(u), active[u]);
                }
            }
        });
    }
}
