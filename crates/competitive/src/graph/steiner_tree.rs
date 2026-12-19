use super::{
    AdditiveOperation, BitDpExt, Bounded, Graph, Monoid, PartialIgnoredOrd, ShortestPathExt,
    ShortestPathSemiRing, UnionFind, VertexMap, Zero,
    shortest_path::{DijkstraQueue, OptionSp, StandardSp},
};
#[cfg(target_arch = "x86_64")]
use super::{SimdBackend, simd_backend};
use std::{cmp::Reverse, collections::BinaryHeap, marker::PhantomData, ops::Add};

pub trait SteinerTreeExt: Graph {
    fn steiner_tree(&self) -> SteinerTreeBuilder<'_, Self, (), ()>
    where
        Self: Sized,
    {
        SteinerTreeBuilder {
            graph: self,
            _marker: PhantomData,
        }
    }
}
impl<G> SteinerTreeExt for G where G: Graph + ?Sized {}

pub struct SteinerTreeBuilder<
    'g,
    G,
    S,
    Q = BinaryHeap<
        PartialIgnoredOrd<Reverse<<S as ShortestPathSemiRing>::T>, <G as Graph>::Vertex>,
    >,
> where
    G: Graph,
{
    graph: &'g G,
    _marker: PhantomData<fn() -> (S, Q)>,
}

impl<'g, G> SteinerTreeBuilder<'g, G, (), ()>
where
    G: Graph,
{
    pub fn with_sp<T>(self) -> SteinerTreeBuilder<'g, G, T>
    where
        T: ShortestPathSemiRing,
    {
        SteinerTreeBuilder {
            graph: self.graph,
            _marker: PhantomData,
        }
    }

    pub fn with_standard_sp<M>(self) -> SteinerTreeBuilder<'g, G, StandardSp<M>>
    where
        M: Monoid<T: Bounded + Ord>,
    {
        self.with_sp()
    }

    pub fn with_standard_sp_additive<T>(
        self,
    ) -> SteinerTreeBuilder<'g, G, StandardSp<AdditiveOperation<T>>>
    where
        T: Clone + Zero + Add<Output = T> + Bounded + Ord,
    {
        self.with_sp()
    }

    pub fn with_option_sp<M>(self) -> SteinerTreeBuilder<'g, G, OptionSp<M>>
    where
        M: Monoid<T: Ord>,
    {
        self.with_sp()
    }

    pub fn with_option_sp_additive<T>(
        self,
    ) -> SteinerTreeBuilder<'g, G, OptionSp<AdditiveOperation<T>>>
    where
        T: Clone + Zero + Add<Output = T> + Ord,
    {
        self.with_sp()
    }
}

impl<'g, G, S, Q> SteinerTreeBuilder<'g, G, S, Q>
where
    G: Graph,
    S: ShortestPathSemiRing,
{
    pub fn with_queue<R>(self) -> SteinerTreeBuilder<'g, G, S, R>
    where
        R: DijkstraQueue<S::T, G::Vertex>,
    {
        SteinerTreeBuilder {
            graph: self.graph,
            _marker: PhantomData,
        }
    }

    /// Requires commutative multiplication and nonnegative edge weights.
    /// Finite products must fit, including all-pairs paths. Reconstruction reuses `weight`.
    pub fn solve<M, I>(&self, terminals: I, weight: M) -> SteinerTreeOutput<'g, S, G, M>
    where
        M: Fn(G::Label) -> S::T,
        I: IntoIterator<Item = G::Vertex>,
        G: VertexMap<usize> + VertexMap<S::T>,
        Q: DijkstraQueue<S::T, G::Vertex>,
    {
        let graph = self.graph;
        let mut index = graph.construct_vmap(|| 0);
        for (i, u) in graph.vertices().enumerate() {
            graph.vmap_set(&mut index, u, i);
        }
        let terminals: Vec<_> = terminals.into_iter().collect();
        let states = if terminals.is_empty() {
            0
        } else {
            1 << terminals.len()
        };
        let mut tree = SteinerTreeOutput {
            graph,
            weight,
            index,
            terminals,
            dp: vec![S::inf(); states * graph.vsize()],
        };
        if states > 0 {
            tree.compute::<Q>();
        }
        tree
    }
}

pub struct SteinerTreeOutput<'g, S, G, M>
where
    G: Graph + VertexMap<usize>,
    S: ShortestPathSemiRing,
{
    graph: &'g G,
    weight: M,
    index: G::Vmap,
    terminals: Vec<G::Vertex>,
    dp: Vec<S::T>,
}

impl<S, G, M> SteinerTreeOutput<'_, S, G, M>
where
    G: Graph + VertexMap<usize>,
    S: ShortestPathSemiRing,
    M: Fn(G::Label) -> S::T,
{
    pub fn minimum_from_source(&self, source: G::Vertex) -> S::T {
        if self.dp.is_empty() {
            S::source()
        } else {
            self.dp[self.dp.len() - self.graph.vsize() + self.id(source)].clone()
        }
    }

    /// For undirected graphs with nonnegative additive weights.
    /// Returns `None` when the terminals cannot be connected to `source`.
    pub fn edges_from_source(&self, source: G::Vertex) -> Option<Vec<G::Label>>
    where
        G::Label: Clone,
    {
        if self.dp.is_empty() {
            return Some(vec![]);
        }
        if self.minimum_from_source(source) == S::inf() {
            return None;
        }
        let n = self.graph.vsize();
        let mut uf = UnionFind::new(n);
        let mut edges = vec![];
        let mut stack = vec![(self.dp.len() / n - 1, source)];
        let mut prev = vec![None; n];
        let mut queue = vec![];
        while let Some((bit, start)) = stack.pop() {
            let row = &self.dp[bit * n..][..n];
            queue.push(start);
            let mut head = 0;
            let mut u = loop {
                let u = queue[head];
                head += 1;
                let i = self.id(u);
                if bit.is_power_of_two() {
                    if u == self.terminals[bit.trailing_zeros() as usize] {
                        break u;
                    }
                } else if let Some(sub) = splits(bit).find(|&sub| {
                    S::mul(&self.dp[sub * n + i], &self.dp[(bit ^ sub) * n + i]) == row[i]
                }) {
                    stack.push((sub, u));
                    stack.push((bit ^ sub, u));
                    break u;
                }
                for edge in self.graph.neighbors(u) {
                    let v = edge.to;
                    let j = self.id(v);
                    if v != start
                        && prev[j].is_none()
                        && S::mul(&row[j], &(self.weight)(edge.label.clone())) == row[i]
                    {
                        prev[j] = Some((u, edge.label));
                        queue.push(v);
                    }
                }
            };
            while let Some((v, label)) = prev[self.id(u)].take() {
                if uf.unite(self.id(u), self.id(v)) {
                    edges.push(label);
                }
                u = v;
            }
            for v in queue.drain(..) {
                prev[self.id(v)] = None;
            }
        }
        Some(edges)
    }

    fn id(&self, u: G::Vertex) -> usize {
        *self.graph.vmap_get(&self.index, u)
    }

    fn compute<Q>(&mut self)
    where
        G: VertexMap<S::T>,
        Q: DijkstraQueue<S::T, G::Vertex>,
    {
        let n = self.graph.vsize();
        let graph = self.graph;
        let relax = |bit: usize, row: &mut [S::T]| {
            let mut heap = Q::default();
            let mut dist = graph.construct_vmap(S::inf);
            for (u, d) in graph.vertices().zip(&*row) {
                graph.vmap_set(&mut dist, u, d.clone());
            }
            if bit.is_power_of_two() {
                heap.push(S::source(), self.terminals[bit.trailing_zeros() as usize]);
            } else {
                // Only improvements to vertices already scanned need propagating.
                for (i, u) in graph.vertices().enumerate() {
                    let d: &S::T = graph.vmap_get(&dist, u);
                    if d == &S::inf() {
                        continue;
                    }
                    let d = d.clone();
                    for edge in graph.neighbors(u) {
                        let nd = S::mul(&d, &(self.weight)(edge.label));
                        if S::add_assign(graph.vmap_get_mut(&mut dist, edge.to), &nd)
                            && *<G as VertexMap<usize>>::vmap_get(graph, &self.index, edge.to) < i
                        {
                            heap.push(nd, edge.to);
                        }
                    }
                }
            }
            while let Some((d, u)) = heap.pop() {
                let current: &S::T = graph.vmap_get(&dist, u);
                if current != &d {
                    continue;
                }
                for edge in graph.neighbors(u) {
                    let nd = S::mul(&d, &(self.weight)(edge.label));
                    if S::add_assign(graph.vmap_get_mut(&mut dist, edge.to), &nd) {
                        heap.push(nd, edge.to);
                    }
                }
            }
            for (u, d) in graph.vertices().zip(row) {
                d.clone_from(graph.vmap_get(&dist, u));
            }
        };
        for (i, &u) in self.terminals.iter().enumerate() {
            let j = self.id(u);
            self.dp[(n << i) + j] = S::source();
        }
        crate::avx_helper!(@versions avx512, avx2; <S, G>(
            dp: &mut [S::T], graph: &G, weight: impl Fn(G::Label) -> S::T,
            relax: impl FnMut(usize, &mut [S::T]),
        ) where S: ShortestPathSemiRing, G: Graph + VertexMap<usize> {
            fill::<S, G>(dp, graph, weight, relax);
        });
        // SAFETY: the dispatcher checks the features used by each kernel.
        crate::avx_helper!(@dispatch simd_backend, SimdBackend;
            unsafe { avx512::<S, G>(&mut self.dp, graph, &self.weight, relax) },
            unsafe { avx2::<S, G>(&mut self.dp, graph, &self.weight, relax) },
            fill::<S, G>(&mut self.dp, graph, &self.weight, relax)
        );
    }
}

fn splits(bit: usize) -> impl Iterator<Item = usize> {
    bit.subsets()
        .skip(1)
        .take_while(move |&sub| sub > bit ^ sub)
}

#[inline(always)]
fn fill<S, G>(
    dp: &mut [S::T],
    graph: &G,
    weight: impl Fn(G::Label) -> S::T,
    mut relax: impl FnMut(usize, &mut [S::T]),
) where
    S: ShortestPathSemiRing,
    G: Graph + VertexMap<usize>,
{
    let n = graph.vsize();
    let states = dp.len() / n;
    let dist = if n <= 576 && n <= 384 * states / n {
        graph.sp::<S>().warshall_floyd_matrix(weight)
    } else {
        Vec::new()
    };
    let inf = S::inf();
    let mut full = !dist.contains(&inf);
    let mut init = Vec::new();
    for bit in 1..states {
        let (prev, current) = dp.split_at_mut(bit * n);
        let row = &mut current[..n];
        let part = |sub: usize| &prev[sub * n..][..n];
        let mut pairs = splits(bit);
        while let Some(sub) = pairs.next() {
            let (a, b) = (part(sub), part(bit ^ sub));
            if full && let Some(other) = pairs.next() {
                let (c, e) = (part(other), part(bit ^ other));
                for i in 0..n {
                    let mut best = S::mul(&a[i], &b[i]);
                    S::add_assign(&mut best, &S::mul(&c[i], &e[i]));
                    S::add_assign(&mut best, &row[i]);
                    row[i] = best;
                }
            } else {
                for ((d, a), b) in row.iter_mut().zip(a).zip(b) {
                    if full || (a != &inf && b != &inf) {
                        let mut best = S::mul(a, b);
                        S::add_assign(&mut best, d);
                        *d = best;
                    }
                }
            }
        }
        if dist.is_empty() {
            relax(bit, row);
            // Later splits use only terminals whose singleton rows have been processed.
            if bit.is_power_of_two() {
                full &= !row.contains(&inf);
            }
        } else {
            init.clear();
            init.extend_from_slice(row);
            let mut sources = init.iter().zip(dist.chunks_exact(n)).enumerate();
            while let Some((i, (d, path))) = sources.next() {
                // An improved source is dominated by the source that improved it.
                if d == &inf || d != &row[i] {
                    continue;
                }
                if full
                    && let Some((_, (other, next))) =
                        sources.find(|(j, (e, _))| **e != inf && **e == row[*j])
                {
                    for j in 0..n {
                        let mut best = S::mul(d, &path[j]);
                        S::add_assign(&mut best, &S::mul(other, &next[j]));
                        S::add_assign(&mut best, &row[j]);
                        row[j] = best;
                    }
                    continue;
                }
                for (v, w) in row.iter_mut().zip(path) {
                    if full || w != &inf {
                        let mut best = S::mul(d, w);
                        S::add_assign(&mut best, v);
                        *v = best;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        algebra::AdditiveOperation, data_structure::RadixHeapU64, graph::UndirectedSparseGraph,
        tools::Xorshift,
    };

    #[test]
    fn test_steiner_tree() {
        let check = |n: usize, edges: &[(usize, usize, u64)], terminals: &[usize]| {
            let graph = UndirectedSparseGraph::from_edges(
                n,
                edges.iter().map(|&(u, v, _)| (u, v)).collect(),
            );
            let standard = graph
                .steiner_tree()
                .with_standard_sp_additive()
                .with_queue::<RadixHeapU64<_>>()
                .solve(terminals.iter().copied(), |eid| edges[eid].2);
            let optional = graph
                .steiner_tree()
                .with_option_sp::<AdditiveOperation<_>>()
                .solve(terminals.iter().copied(), |eid| Some(edges[eid].2));
            for source in 0..n {
                let mut expected = None;
                for mask in 0..1usize << edges.len() {
                    let mut reachable = vec![false; n];
                    reachable[source] = true;
                    let mut stack = vec![source];
                    while let Some(u) = stack.pop() {
                        for (eid, &(a, b, _)) in edges.iter().enumerate() {
                            if mask >> eid & 1 == 0 {
                                continue;
                            }
                            let v = if a == u {
                                b
                            } else if b == u {
                                a
                            } else {
                                continue;
                            };
                            if !reachable[v] {
                                reachable[v] = true;
                                stack.push(v);
                            }
                        }
                    }
                    if terminals.iter().all(|&t| reachable[t]) {
                        let cost: u64 = edges
                            .iter()
                            .enumerate()
                            .filter(|&(eid, _)| mask >> eid & 1 != 0)
                            .map(|(_, e)| e.2)
                            .sum();
                        expected = Some(expected.map_or(cost, |best: u64| best.min(cost)));
                    }
                }
                assert_eq!(
                    standard.minimum_from_source(source),
                    expected.unwrap_or(u64::MAX)
                );
                assert_eq!(optional.minimum_from_source(source), expected);
                for restored in [
                    standard.edges_from_source(source),
                    optional.edges_from_source(source),
                ] {
                    assert_eq!(restored.is_some(), expected.is_some());
                    if let Some(restored) = restored {
                        let mut reachable = vec![false; n];
                        reachable[source] = true;
                        let mut stack = vec![source];
                        while let Some(u) = stack.pop() {
                            for &eid in &restored {
                                let (a, b, _) = edges[eid];
                                let v = if a == u {
                                    b
                                } else if b == u {
                                    a
                                } else {
                                    continue;
                                };
                                if !reachable[v] {
                                    reachable[v] = true;
                                    stack.push(v);
                                }
                            }
                        }
                        assert!(terminals.iter().all(|&t| reachable[t]));
                        assert_eq!(
                            restored.iter().map(|&eid| edges[eid].2).sum::<u64>(),
                            expected.unwrap()
                        );
                        assert_eq!(restored.len() + 1, reachable.iter().filter(|&&v| v).count());
                    }
                }
            }
        };
        check(
            64,
            &[
                (63, 61, 2),
                (61, 2, 1),
                (2, 1, 0),
                (1, 0, 0),
                (0, 2, 0),
                (61, 3, 2),
                (5, 4, 1),
            ],
            &[63, 3],
        );
        for n in 1..=4 {
            let pairs: Vec<_> = (0..n)
                .flat_map(|u| (u + 1..n).map(move |v| (u, v)))
                .collect();
            for code in 0..3usize.pow(pairs.len() as u32) {
                let edges: Vec<_> = pairs
                    .iter()
                    .enumerate()
                    .filter_map(|(i, &(u, v))| {
                        let value = code / 3usize.pow(i as u32) % 3;
                        (value != 0).then_some((u, v, value.saturating_sub(1) as u64))
                    })
                    .collect();
                for subset in 0..1usize << n {
                    let terminals: Vec<_> = (0..n).filter(|&u| subset >> u & 1 != 0).collect();
                    check(n, &edges, &terminals);
                }
            }
        }
        let mut rng = Xorshift::default();
        for n in 1..=7 {
            for case in 0..16 {
                let mut edges = match case % 4 {
                    0 => vec![],
                    1 => (1..n).map(|u| (u - 1, u, rng.rand(3))).collect(),
                    2 => (1..n).map(|u| (0, u, rng.rand(3))).collect(),
                    _ => (0..6)
                        .map(|_| {
                            (
                                rng.rand(n as u64) as usize,
                                rng.rand(n as u64) as usize,
                                rng.rand(3),
                            )
                        })
                        .collect(),
                };
                if case % 4 == 3 {
                    edges.push(edges[0]);
                    edges.push((0, 0, 0));
                }
                if case >= 8 {
                    for e in &mut edges {
                        e.2 *= 1_000_000_000;
                    }
                }
                let subset = if case % 4 == 0 {
                    0
                } else if case % 4 == 1 {
                    (1 << n) - 1
                } else {
                    rng.rand(1 << n)
                };
                let mut terminals: Vec<_> = (0..n).filter(|&u| subset >> u & 1 != 0).collect();
                if let Some(&t) = terminals.first() {
                    terminals.push(t);
                }
                check(n, &edges, &terminals);
            }
        }
    }
}
