use super::HeavyLightDecomposition;
use std::ops::Range;

/// Storage for one chain. Use DualSegmentTree for general actions and
/// DaryDualSegmentTree when a matching SIMD kernel is available.
/// Short chains keep encoded values instead, so `apply_slice` must act as
/// `update` and `decode` must agree with `get`.
pub trait HeavyLightPathUpdateBackend {
    type Key;
    type Value;
    type Action: Clone;
    fn encode(key: Self::Key) -> Self::Value;
    fn decode(value: &Self::Value) -> Self::Key;
    fn from_keys(keys: impl ExactSizeIterator<Item = Self::Key>) -> Self;
    fn get(&self, index: usize) -> Self::Key;
    fn update(&mut self, range: Range<usize>, action: Self::Action);
    fn apply_slice(values: &mut [Self::Value], action: &Self::Action);
}

/// Path actions and vertex access, with independent storage per heavy chain.
/// For few operations or mixed path and subtree updates, use one dual segment
/// tree in DFS order with `path_vertices` and `subtree_range` to avoid
/// allocating and initializing a tree for each long chain.
pub struct HeavyLightPathUpdate<'a, S>
where
    S: HeavyLightPathUpdateBackend,
{
    tree: &'a HeavyLightDecomposition,
    // A long chain uses its tree index, a short one the complement of its offset.
    // These ranges are disjoint since long.len() + short.len() <= tree.len().
    chain: Vec<u32>,
    short: Vec<S::Value>,
    long: Vec<S>,
}

impl HeavyLightDecomposition {
    /// `values` is indexed by vertex, not by DFS index.
    pub fn build_update<S>(&self, values: &[S::Key]) -> HeavyLightPathUpdate<'_, S>
    where
        S: HeavyLightPathUpdateBackend<Key: Clone>,
    {
        assert_eq!(values.len(), self.len());
        let mut chain = vec![0; self.len()];
        let mut short = Vec::new();
        let mut long = Vec::new();
        let mut start = 0;
        while start < self.len() {
            let mut end = start + 1;
            while end < self.len() && self.chain_head(end) == start {
                end += 1;
            }
            let keys = (start..end).map(|i| values[self.vertex(i)].clone());
            if end - start <= 16 {
                chain[start] = !(short.len() as u32);
                short.extend(keys.map(S::encode));
            } else {
                chain[start] = long.len() as u32;
                long.push(S::from_keys(keys));
            }
            start = end;
        }
        HeavyLightPathUpdate {
            tree: self,
            chain,
            short,
            long,
        }
    }
}

impl<S> HeavyLightPathUpdate<'_, S>
where
    S: HeavyLightPathUpdateBackend,
{
    pub fn get(&self, v: usize) -> S::Key {
        let i = self.tree.index(v);
        let start = self.tree.chain_head(i);
        let k = self.chain[start];
        if let Some(chain) = self.long.get(k as usize) {
            chain.get(i - start)
        } else {
            S::decode(&self.short[!k as usize + (i - start)])
        }
    }

    pub fn update_vertices(&mut self, u: usize, v: usize, action: S::Action) {
        let tree = self.tree;
        tree.path_vertices(u, v, |l, r| self.update_chain(l, r, &action));
    }

    /// As in `update_vertices`, for edges stored at their deeper endpoints.
    pub fn update_edges(&mut self, u: usize, v: usize, action: S::Action) {
        let tree = self.tree;
        tree.path_edges(u, v, |l, r| self.update_chain(l, r, &action));
    }

    fn update_chain(&mut self, l: usize, r: usize, action: &S::Action) {
        let start = self.tree.chain_head(l);
        let range = l - start..r - start;
        let k = self.chain[start];
        if let Some(chain) = self.long.get_mut(k as usize) {
            chain.update(range, action.clone());
        } else {
            let offset = !k as usize;
            S::apply_slice(
                &mut self.short[offset + range.start..offset + range.end],
                action,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        algebra::LinearAct,
        data_structure::{DaryAffinePointKernel, DaryDualSegmentTree, DualSegmentTree},
        num::mint_basic::MInt998244353 as M,
        tools::{
            Xorshift,
            testutil::{for_each_tree, parent_and_depth, tree_path},
        },
        tree::{HeavyLightPathUpdateBackend, RootedTree},
    };
    use std::ops::Range;

    // Decoding drops y, so chains must keep kernel values between updates.
    struct Rotation(Vec<(i32, i32)>);
    impl HeavyLightPathUpdateBackend for Rotation {
        type Key = i32;
        type Value = (i32, i32);
        type Action = ();

        fn encode(x: i32) -> Self::Value {
            (x, 0)
        }
        fn decode(&(x, _): &Self::Value) -> i32 {
            x
        }
        fn from_keys(keys: impl ExactSizeIterator<Item = i32>) -> Self {
            Self(keys.map(Self::encode).collect())
        }
        fn get(&self, index: usize) -> i32 {
            Self::decode(&self.0[index])
        }
        fn update(&mut self, range: Range<usize>, action: ()) {
            Self::apply_slice(&mut self.0[range], &action);
        }
        fn apply_slice(values: &mut [Self::Value], _: &()) {
            for value in values {
                *value = (-value.1, value.0);
            }
        }
    }

    #[test]
    fn path_actions() {
        for n in [1, 2, 15, 16, 17, 33] {
            let hld = RootedTree::from_ordered_parents(0..n - 1).hld();
            let mut f = hld.build_update::<Rotation>(&vec![1; n]);
            for x in [0, -1, 0, 1] {
                f.update_vertices(0, n - 1, ());
                for v in 0..n {
                    assert_eq!(f.get(v), x);
                }
            }
        }
        let mut rng = Xorshift::default();
        for_each_tree(192, |graph| {
            let n = graph.vertices_size();
            let root = rng.random(0..n);
            let (parent, depth) = parent_and_depth(graph, root);
            let hld = graph.rooted_tree(root).hld();
            let mut values: Vec<_> = (0..n).map(M::from).collect();
            let mut affine = hld.build_update::<DualSegmentTree<LinearAct<M>>>(&values);
            let mut fast = hld.build_update::<DaryDualSegmentTree<DaryAffinePointKernel>>(&values);
            for i in 0..2 * n {
                let u = rng.random(0..n);
                let v = if i == 0 { u } else { rng.random(0..n) };
                let a = M::from(i % 5);
                let b = M::from(rng.random(0..n));
                let mut path = tree_path(u, v, &parent, &depth);
                if i % 2 == 0 {
                    affine.update_vertices(u, v, (a, b));
                    fast.update_vertices(u, v, (a, b));
                } else {
                    affine.update_edges(u, v, (a, b));
                    fast.update_edges(u, v, (a, b));
                    let lca = *path.iter().min_by_key(|&&w| depth[w]).unwrap();
                    path.retain(|&w| w != lca);
                }
                for w in path {
                    values[w] = a * values[w] + b;
                }
                for w in [u, v, rng.random(0..n)] {
                    assert_eq!(affine.get(w), values[w]);
                    assert_eq!(fast.get(w), values[w]);
                }
            }
        });
    }
}
