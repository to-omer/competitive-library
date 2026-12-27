use super::{Group, LevelAncestor, UndirectedSparseGraph, advise_huge_pages};
use std::sync::OnceLock;

/// Decomposes a total function into cycles with in-trees in O(n) time and space.
/// Use `()` for unweighted jumps, or a group for ordered path products.
/// `Doubling` handles partial functions, monoids without inverses, and searches along a path.
pub struct FunctionalGraph<M>
where
    M: Group,
{
    nodes: Vec<Node>,
    ranges: Vec<(u32, u32)>,
    order: Vec<u32>,
    prefix_up: Vec<M::T>,
    ancestors: OnceLock<LevelAncestor>,
}

impl<M> FunctionalGraph<M>
where
    M: Group,
{
    pub fn new(size: usize, f: impl Fn(usize) -> (usize, M::T)) -> Self {
        let mut nodes = Vec::with_capacity(size);
        advise_huge_pages(&mut nodes);
        nodes.resize(size, Node::default());
        let mut prefix_up = vec![M::unit(); size];
        let mut ranges = Vec::new();
        let mut path = Vec::with_capacity(size);
        for i in 0..size {
            if nodes[i].next != 0 {
                continue;
            }
            let (v, w) = f(i);
            if nodes[v].next != 0 {
                nodes[i] = Node {
                    next: v as u32 + 1,
                    depth: nodes[v].depth + 1,
                    ..nodes[v]
                };
                prefix_up[i] = M::operate(&w, &prefix_up[v]);
                continue;
            }
            let begin = path.len();
            nodes[i] = Node {
                next: v as u32 + 1,
                depth: 0,
                id: ranges.len() as u32,
                pos: begin as u32,
            };
            path.push(i as u32);
            prefix_up[i] = w;
            let mut u = v;
            while nodes[u].next == 0 {
                let (v, w) = f(u);
                nodes[u] = Node {
                    next: v as u32 + 1,
                    depth: 0,
                    id: ranges.len() as u32,
                    pos: path.len() as u32,
                };
                prefix_up[u] = w;
                path.push(u as u32);
                u = v;
            }
            // Earlier walks only refer to positions below begin.
            let mut end = path.len();
            if nodes[u].pos as usize >= begin {
                end = nodes[u].pos as usize;
                for pair in path[end..].windows(2).rev() {
                    let (v, w) = (pair[0] as usize, pair[1] as usize);
                    prefix_up[v] = M::operate(&prefix_up[v], &prefix_up[w]);
                }
                ranges.push((end as u32, path.len() as u32));
            }
            let mut parent = nodes[u];
            for &v in path[begin..end].iter().rev() {
                let v = v as usize;
                prefix_up[v] = M::operate(&prefix_up[v], &prefix_up[u]);
                parent.depth += 1;
                parent.next = u as u32 + 1;
                nodes[v] = parent;
                u = v;
            }
        }
        Self {
            nodes,
            ranges,
            order: path,
            prefix_up,
            ancestors: OnceLock::new(),
        }
    }

    /// Cycles in successor order, indexed by `cycle_id`.
    pub fn cycles(&self) -> impl ExactSizeIterator<Item = &[u32]> {
        self.ranges
            .iter()
            .map(|s| &self.order[s.0 as usize..s.1 as usize])
    }

    pub fn cycle_id(&self, u: usize) -> usize {
        self.nodes[u].id as usize
    }

    pub fn cycle_entry(&self, u: usize) -> usize {
        self.order[self.nodes[u].pos as usize] as usize
    }

    pub fn depth_to_cycle(&self, u: usize) -> usize {
        self.nodes[u].depth as usize
    }

    /// Applies the function k times. Long jumps within a tree share a lazy O(n) index.
    pub fn jump(&self, u: usize, k: usize) -> usize {
        let node = self.nodes[u];
        if k >= node.depth as usize {
            let (l, r) = self.ranges[node.id as usize];
            let (l, r) = (l as usize, r as usize);
            let j = node.pos as usize + (k - node.depth as usize) % (r - l);
            return self.order[if j < r { j } else { j - (r - l) }] as usize;
        }
        if k < 48 {
            return self.walk(u, k);
        }
        let index = self.ancestors.get_or_init(|| {
            let root = self.nodes.len();
            let edges = self
                .nodes
                .iter()
                .enumerate()
                .map(|(i, x)| {
                    let parent = if x.depth == 0 {
                        root
                    } else {
                        x.next as usize - 1
                    };
                    (i, parent)
                })
                .collect();
            UndirectedSparseGraph::from_edges(root + 1, edges).level_ancestor(root)
        });
        index.la(u, k).unwrap()
    }

    /// Returns the destination and the ordered product of the k traversed edges.
    pub fn kth(&self, u: usize, k: usize) -> (usize, M::T) {
        let v = self.jump(u, k);
        let node = self.nodes[u];
        // Prefixes end at the cycle boundary. Insert full laps before cancelling the suffix.
        let mut acc = self.prefix_up[u].clone();
        if k > node.depth as usize {
            let (l, r) = self.ranges[node.id as usize];
            let turns = (k - node.depth as usize) / ((r - l) as usize)
                + usize::from(self.nodes[v].pos < node.pos);
            if turns != 0 {
                let lap = &self.prefix_up[self.order[l as usize] as usize];
                M::operate_assign(&mut acc, &M::pow(lap.clone(), turns));
            }
        }
        (v, M::operate(&acc, &M::inverse(&self.prefix_up[v])))
    }

    /// Answers `kth` queries `(u, k)` in input order in O(n + q) time plus group powers.
    /// Faster than repeated `kth` when many queries stop inside the trees.
    pub fn kth_multiple(
        &self,
        queries: impl IntoIterator<Item = (usize, usize)>,
    ) -> Vec<(usize, M::T)> {
        let queries = queries.into_iter();
        let mut ans = Vec::with_capacity(queries.size_hint().0);
        let mut pending = Vec::new();
        // Bound the total walk length to keep batched queries linear.
        let mut budget = self.nodes.len() / 32;
        let mut heads = Vec::new();
        for (u, k) in queries {
            let d = self.depth_to_cycle(u);
            if k >= d {
                ans.push(self.kth(u, k));
            } else if k <= budget {
                budget -= k;
                let v = self.walk(u, k);
                ans.push((
                    v,
                    M::operate(&self.prefix_up[u], &M::inverse(&self.prefix_up[v])),
                ));
            } else {
                if heads.is_empty() {
                    heads.resize(self.nodes.len(), (!0u32, !0u32));
                }
                let index = pending.len() as u32;
                pending.push((ans.len() as u32, (d - k) as u32, heads[u].0));
                heads[u].0 = index;
                ans.push((u, self.prefix_up[u].clone()));
            }
        }
        if pending.is_empty() {
            return ans;
        }
        let mut links = vec![!0u32; self.nodes.len()];
        for (u, x) in self.nodes.iter().enumerate() {
            if x.depth != 0 {
                links[u] = std::mem::replace(&mut heads[x.next as usize - 1].1, u as u32);
            }
        }
        // Walk each in-tree with the ancestor at depth d in path[d].
        let mut path = Vec::new();
        for &root in self.cycles().flatten() {
            let mut v = root;
            while v != !0 {
                path.push(v);
                let (mut q, child) = heads[v as usize];
                while q != !0 {
                    let (i, d, next) = pending[q as usize];
                    let ancestor = path[d as usize] as usize;
                    let (pos, acc) = &mut ans[i as usize];
                    *pos = ancestor;
                    M::operate_assign(acc, &M::inverse(&self.prefix_up[ancestor]));
                    q = next;
                }
                v = child;
                while v == !0
                    && let Some(u) = path.pop()
                {
                    v = links[u as usize];
                }
            }
        }
        ans
    }

    fn walk(&self, mut u: usize, k: usize) -> usize {
        for _ in 0..k {
            u = self.nodes[u].next as usize - 1;
        }
        u
    }
}

#[derive(Clone, Copy, Default)]
struct Node {
    // One-based successor. Zero marks an unvisited vertex.
    next: u32,
    depth: u32,
    id: u32,
    pos: u32,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        algebra::{LinearOperation, Magma as _, Unital as _},
        algorithm::Doubling,
        num::mint_basic::MInt998244353,
        tools::{Xorshift, testutil::exhaustive_sequences},
    };

    fn check(next: &[usize]) {
        let graph = FunctionalGraph::<()>::new(next.len(), |u| (next[u], ()));
        let cycles: Vec<_> = graph.cycles().collect();
        let mut seen = vec![false; cycles.len()];
        let mut queries = Vec::new();
        let mut answers = Vec::new();
        for s in 0..next.len() {
            let mut path = Vec::new();
            let mut u = s;
            while !path.contains(&u) {
                path.push(u);
                u = next[u];
            }
            let depth = path.iter().position(|&v| u == v).unwrap();
            let id = graph.cycle_id(s);
            seen[id] = true;
            let ring = cycles[id];
            assert_eq!(ring.len(), path.len() - depth);
            assert_eq!(graph.depth_to_cycle(s), depth);
            assert_eq!(graph.cycle_entry(s), u);
            let first = ring.iter().position(|&v| v as usize == u).unwrap();
            for (i, &v) in path[depth..].iter().enumerate() {
                assert_eq!(ring[(first + i) % ring.len()] as usize, v);
            }
            for k in (0..=path.len() * 2).chain([usize::MAX - 1, usize::MAX]) {
                queries.push((s, k));
                answers.push((
                    path[if k < depth {
                        k
                    } else {
                        depth + (k - depth) % ring.len()
                    }],
                    (),
                ));
            }
        }
        assert!(seen.into_iter().all(|x| x));
        for (&(u, k), &(v, ())) in queries.iter().zip(&answers) {
            assert_eq!(graph.jump(u, k), v);
        }
        assert_eq!(graph.kth_multiple(queries), answers);
    }

    #[test]
    fn decomposition_and_jumps() {
        for n in 0usize..=6 {
            for next in exhaustive_sequences(0..n, n..=n) {
                check(&next);
            }
        }
        let mut rng = Xorshift::default();
        for n in 1usize..=100 {
            let mut order: Vec<_> = (0..n).collect();
            rng.shuffle(&mut order);
            let mut next = vec![0; n];
            for (i, &v) in order.iter().enumerate() {
                next[v] = order[(i + 1).min(n - 1)];
            }
            check(&next);
            for v in &mut next {
                *v = rng.random(0..n);
            }
            check(&next);
        }
    }

    #[test]
    fn path_products() {
        let mut rng = Xorshift::default();
        type M = LinearOperation<MInt998244353>;
        for _ in 0..200 {
            let n = rng.random(1usize..50);
            let to: Vec<_> = rng.random_iter(0..n).take(n).collect();
            let w: Vec<_> = rng
                .random_iter((1..MInt998244353::get_mod(), 0..MInt998244353::get_mod()))
                .take(n)
                .map(|(a, b)| (MInt998244353::new(a), MInt998244353::new(b)))
                .collect();
            let graph = FunctionalGraph::<M>::new(n, |i| (to[i], w[i]));
            let mut doubling = Doubling::<M>::new(n, |i| (to[i], w[i]));
            let mut queries = vec![];
            let mut results = vec![];
            for s in 0..n {
                let mut pos = s;
                let mut acc = M::unit();
                for k in 0..200 {
                    assert_eq!(graph.kth(s, k), (pos, acc));
                    queries.push((s, k));
                    results.push((pos, acc));
                    acc = M::operate(&acc, &w[pos]);
                    pos = to[pos];
                }
                for _ in 0..5 {
                    let k = rng.random(..);
                    let expected = doubling.kth(s, k);
                    assert_eq!(graph.kth(s, k), expected);
                    queries.push((s, k));
                    results.push(expected);
                }
            }
            assert_eq!(graph.kth_multiple(queries), results);
        }
    }
}
