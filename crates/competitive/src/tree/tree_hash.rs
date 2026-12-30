use super::{
    Associative, Commutative, EdgeListGraph, Magma, ReRooting, RootedTree, TreeEdge, Unital,
    Xorshift,
};
use std::hash::{DefaultHasher, Hash, Hasher};

/// Compare hashes only within one seed and one label type. Equal hashes may collide.
/// For exact results on rooted trees, use `RootedTree::subtree_classes` within one tree
/// or `RootedTree::canonical_form` across trees.
#[derive(Default, Debug)]
pub struct TreeHasher {
    rv: Vec<u64>,
    rng: Xorshift,
}

impl<D> EdgeListGraph<D> {
    /// Hash of the unrooted tree, ignoring edge directions.
    pub fn tree_hash(&self, hasher: &mut TreeHasher) -> u64 {
        let tree = RootedTree::from_edges_at_center(self.vertices_size(), self.edges().copied());
        hasher.hash_branches(&tree, true, |_, hash| hash)
    }

    /// Hash of the unrooted tree with vertex labels, ignoring edge directions.
    /// Not comparable with `TreeHasher::labeled_subtree_hashes`.
    pub fn labeled_tree_hash<T>(&self, hasher: &mut TreeHasher, labels: &[T]) -> u64
    where
        T: Hash,
    {
        let tree = RootedTree::from_edges_at_center(self.vertices_size(), self.edges().copied());
        let seeded = hasher.label_hasher();
        hasher.hash_branches(&tree, true, |v, hash| {
            labeled(seeded.clone(), hash, &labels[v])
        })
    }
}

impl TreeHasher {
    pub fn new() -> Self {
        Self {
            rv: Vec::new(),
            rng: Xorshift::new(),
        }
    }
    pub fn with_seed(seed: u64) -> Self {
        Self {
            rv: Vec::new(),
            rng: Xorshift::new_with_seed(seed),
        }
    }
    pub fn hash_rooted<E>(&mut self, tree: &RootedTree<E>) -> u64 {
        self.hash_branches(tree, false, |_, hash| hash)
    }

    /// Returns (height in vertices, hash) for all roots and both sides of each edge.
    pub fn subtree_hashes<E>(&mut self, tree: &RootedTree<E>) -> ReRooting<(u32, u64)>
    where
        E: TreeEdge,
    {
        self.reserve_bases(tree.vertices_size());
        tree.reroot_with_sides::<HashProduct>(|&x, _| self.add_root(x), |&x, _, _, _| x)
    }

    /// Hashes of the rooted subtrees with vertex labels, indexed by vertex.
    pub fn labeled_subtree_hashes<E, T>(&mut self, tree: &RootedTree<E>, labels: &[T]) -> Vec<u64>
    where
        T: Hash,
    {
        let seeded = self.label_hasher();
        let salt = self.rv[0];
        let mut hashes = vec![1; tree.vertices_size()];
        for (v, p) in tree.bottom_up() {
            hashes[v] = labeled(seeded.clone(), hashes[v] ^ salt, &labels[v]);
            hashes[p] = multiply(hashes[p], hashes[v]);
        }
        let root = tree.root();
        hashes[root] = labeled(seeded, hashes[root] ^ salt, &labels[root]);
        hashes
    }

    fn hash_branches<E>(
        &mut self,
        tree: &RootedTree<E>,
        unrooted: bool,
        vertex: impl Fn(usize, u64) -> u64,
    ) -> u64 {
        let mut data = vec![HashProduct::unit(); tree.vertices_size()];
        let mut other = 1;
        for (i, (v, p)) in tree.bottom_up().enumerate() {
            self.reserve_bases(data[v].0 as usize + 1);
            let (height, hash) = self.add_root(data[v]);
            let x = (height, vertex(v, hash));
            // Peeling in rounds leaves a center last. With two centers, its
            // last child is strictly taller than all its other branches.
            if unrooted && i + 1 == tree.edges_size() && x.0 > data[p].0 {
                other = x.1;
            } else {
                HashProduct::operate_assign(&mut data[p], &x);
            }
        }
        let x = data[tree.root()];
        self.reserve_bases(x.0 as usize + 1);
        multiply(other, vertex(tree.root(), self.add_root(x).1))
    }

    // Seeded so that no fixed pair of labels collides under every seed.
    fn label_hasher(&mut self) -> DefaultHasher {
        self.reserve_bases(1);
        let mut hasher = DefaultHasher::new();
        hasher.write_u64(self.rv[0]);
        hasher
    }

    fn reserve_bases(&mut self, n: usize) {
        while self.rv.len() < n {
            self.rv.push(self.rng.rand(MOD));
        }
    }

    fn add_root(&self, (height, product): (u32, u64)) -> (u32, u64) {
        let x = product + self.rv[height as usize];
        (height + 1, if x >= MOD { x - MOD } else { x })
    }
}

const MOD: u64 = (1 << 61) - 1;

fn multiply(a: u64, b: u64) -> u64 {
    let product = a as u128 * b as u128;
    let x = (product as u64 & MOD) + (product >> 61) as u64;
    if x >= MOD { x - MOD } else { x }
}

fn labeled<T>(mut hasher: DefaultHasher, hash: u64, label: &T) -> u64
where
    T: Hash,
{
    label.hash(&mut hasher);
    let x = hasher.finish() as u128 * hash as u128;
    ((x as u64) ^ (x >> 64) as u64) % MOD
}

struct HashProduct;
impl Magma for HashProduct {
    type T = (u32, u64);
    fn operate(a: &Self::T, b: &Self::T) -> Self::T {
        (a.0.max(b.0), multiply(a.1, b.1))
    }
}
impl Associative for HashProduct {}
impl Commutative for HashProduct {}
impl Unital for HashProduct {
    fn unit() -> Self::T {
        (0, 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        graph::{Graph, UndirectedEdgeListGraph, UndirectedSparseGraph},
        tools::testutil::{for_each_subtree, for_each_tree},
        tree::{MixedTree, PathTree, StarTree, TreeCenter},
    };
    use std::{
        cmp::Ordering,
        collections::{BTreeMap, HashMap},
    };

    fn vec_len_cmp<T: Ord>(left: &Vec<T>, right: &Vec<T>) -> Ordering {
        match left.len().cmp(&right.len()) {
            Ordering::Equal => left.cmp(right),
            non_eq => non_eq,
        }
    }

    impl UndirectedSparseGraph {
        fn canonical(&self) -> Vec<bool> {
            match self.rooted_tree(0).center() {
                TreeCenter::One(u) => self.canonical_dfs(u, !0),
                TreeCenter::Two(u, v) => {
                    let mut a = self.canonical_dfs(u, v);
                    let mut b = self.canonical_dfs(v, u);
                    match vec_len_cmp(&a, &b) {
                        Ordering::Less | Ordering::Equal => {
                            a.append(&mut b);
                            a
                        }
                        Ordering::Greater => {
                            b.append(&mut a);
                            b
                        }
                    }
                }
            }
        }
        fn canonical_dfs(&self, u: usize, p: usize) -> Vec<bool> {
            let mut v = vec![vec![false]];
            for a in self.neighbors(u) {
                if a.to != p {
                    v.push(self.canonical_dfs(a.to, u));
                }
            }
            v.sort_unstable_by(vec_len_cmp);
            v.push(vec![true]);
            v.into_iter().flatten().collect()
        }
    }

    fn labeled_forms(
        g: &UndirectedSparseGraph,
        labels: &[i64],
        v: usize,
        p: usize,
        forms: &mut [Vec<Option<i64>>],
    ) {
        let mut children = Vec::new();
        for a in g.neighbors(v) {
            if a.to != p {
                labeled_forms(g, labels, a.to, v, forms);
                children.push(a.to);
            }
        }
        children.sort_unstable_by_key(|&u| &forms[u]);
        let mut form = vec![Some(labels[v])];
        for u in children {
            form.extend(&forms[u]);
        }
        form.push(None);
        forms[v] = form;
    }

    #[test]
    fn test_tree_hash() {
        const N: usize = 200;
        const Q: usize = 1000;
        let mut rng = Xorshift::default();
        let mut hasher = TreeHasher::default();
        let mut h2s = HashMap::<u64, Vec<bool>>::new();
        let mut s2h = BTreeMap::new();
        let mut shape_rng = Xorshift::default();
        let shapes = (1..=N).flat_map(|n| {
            let path = shape_rng.random(PathTree(n));
            let star = (n > 2).then(|| shape_rng.random(StarTree(n)));
            std::iter::once(path).chain(star)
        });
        for g in rng.random_iter(MixedTree(1..=N)).take(Q).chain(shapes) {
            let edges =
                UndirectedEdgeListGraph::from_edges(g.vertices_size(), g.edges.iter().copied());
            let h = edges.tree_hash(&mut hasher);
            let s = g.canonical();
            h2s.entry(h)
                .and_modify(|v| assert_eq!(v, &s))
                .or_insert_with(|| s.clone());
            s2h.entry(s).and_modify(|v| assert_eq!(*v, h)).or_insert(h);
        }
        for (n, a, b, edges) in [
            (6, 2, 5, vec![(0, 1), (1, 2), (0, 3), (3, 4), (3, 5)]),
            (
                7,
                0,
                5,
                vec![(0, 1), (1, 2), (2, 3), (3, 4), (4, 5), (2, 6)],
            ),
        ] {
            let mut labels: Vec<_> = (0..n).collect();
            let graph = UndirectedEdgeListGraph::from_edges(n, edges.iter().copied());
            let expected = graph.tree_hash(&mut hasher);
            labels.swap(a, b);
            let renamed = edges.iter().map(|&(u, v)| (labels[v], labels[u]));
            for g in [
                UndirectedEdgeListGraph::from_edges(n, renamed.clone()),
                UndirectedEdgeListGraph::from_edges(n, renamed.rev()),
            ] {
                assert_eq!(g.tree_hash(&mut hasher), expected);
            }
        }
    }

    #[test]
    fn subtree_hashes() {
        let mut rng = Xorshift::default();
        let mut bases = Xorshift::new_with_seed(7);
        let modulus = (1u64 << 61) - 1;
        let salt: Vec<_> = (0..48).map(|_| bases.rand(modulus)).collect();
        for_each_tree(48, |g| {
            let tree = g.rooted_tree(rng.random(0..g.vertices_size()));
            let hld = tree.hld();
            let mut hasher = TreeHasher::with_seed(7);
            let hashes = hasher.subtree_hashes(&tree);
            for_each_subtree(g, |root, v, sub, edges| {
                let mut expected = vec![(0usize, 1u64); sub.len()];
                for &(p, u) in edges.iter().rev() {
                    let (h, product) = expected[u];
                    let hash = (product + salt[h]) % modulus;
                    expected[p].0 = expected[p].0.max(h + 1);
                    expected[p].1 = (expected[p].1 as u128 * hash as u128 % modulus as u128) as u64;
                }
                let (height, product) = expected[0];
                assert_eq!(
                    *hashes.subtree(&hld, v, root),
                    ((height + 1) as u32, (product + salt[height]) % modulus)
                );
                let branch = RootedTree::from_edges(sub.len(), 0, edges.iter().copied());
                assert_eq!(hashes.subtree(&hld, v, root).1, hasher.hash_rooted(&branch));
            });
        });
    }

    #[test]
    fn labeled_hashes() {
        let mut rng = Xorshift::default();
        let mut hasher = TreeHasher::with_seed(17);
        let mut by_hash = HashMap::new();
        let mut by_form = HashMap::new();
        let mut check = |rooted, hash, form: Vec<Option<i64>>| {
            assert_eq!(
                by_hash
                    .entry((rooted, hash))
                    .or_insert_with(|| form.clone()),
                &form
            );
            assert_eq!(*by_form.entry((rooted, form)).or_insert(hash), hash);
        };
        for_each_tree(48, |g| {
            let n = g.vertices_size();
            let edges = UndirectedEdgeListGraph::from_edges(n, g.edges.iter().copied());
            let random: Vec<_> = rng.random_iter(-1..=1).take(n).collect();
            let distinct = (0..n).map(|v| i64::MAX - v as i64).collect();
            for labels in [random, distinct] {
                let mut forms = vec![Vec::new(); n];
                let mut roots = Vec::new();
                for root in 0..n {
                    labeled_forms(g, &labels, root, n, &mut forms);
                    let tree = g.rooted_tree(root);
                    let hashes = hasher.labeled_subtree_hashes(&tree, &labels);
                    for v in 0..n {
                        check(true, hashes[v], forms[v].clone());
                    }
                    roots.push(forms[root].clone());
                }
                let hash = edges.labeled_tree_hash(&mut hasher, &labels);
                check(false, hash, roots.iter().min().unwrap().clone());
                let renamed = g.edges.iter().rev().map(|&(u, v)| (n - 1 - v, n - 1 - u));
                let other = UndirectedEdgeListGraph::from_edges(n, renamed);
                let reversed: Vec<_> = labels.into_iter().rev().collect();
                let mut fresh = TreeHasher::with_seed(17);
                assert_eq!(other.labeled_tree_hash(&mut fresh, &reversed), hash);
                let hashes = fresh.labeled_subtree_hashes(&other.rooted_tree(0), &reversed);
                check(true, hashes[0], roots.swap_remove(n - 1));
            }
        });
        // These labels collide under `DefaultHasher` without a seed.
        let leaf = RootedTree::from_ordered_parents([]);
        assert_ne!(
            hasher.labeled_subtree_hashes(&leaf, &[15980154606775324245u64]),
            hasher.labeled_subtree_hashes(&leaf, &[7634804194059749711u64])
        );
    }
}
