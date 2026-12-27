use super::{BidirectionalSparseGraph, Bounded, Graph, UndirectedEdgeListGraph, Zero};
use std::ops::{AddAssign, Range, Sub, SubAssign};

#[derive(Debug, Clone)]
pub struct DinicBuilder<C> {
    vsize: usize,
    edges: Vec<(usize, usize)>,
    capacities: Vec<C>,
}
impl<C> DinicBuilder<C> {
    pub fn new(vsize: usize, esize_expect: usize) -> Self {
        Self {
            vsize,
            edges: Vec::with_capacity(esize_expect),
            capacities: Vec::with_capacity(esize_expect * 2),
        }
    }
    pub fn add_edge(&mut self, from: usize, to: usize, cap: C)
    where
        C: Zero + PartialOrd,
    {
        self.edges.push((from, to));
        assert!(cap >= C::zero());
        self.capacities.push(cap);
        self.capacities.push(C::zero());
    }
    pub fn gen_graph(&mut self) -> BidirectionalSparseGraph {
        let edges = std::mem::take(&mut self.edges);
        BidirectionalSparseGraph::from_edges(self.vsize, edges)
    }
    pub fn build(self, graph: &BidirectionalSparseGraph) -> Dinic<'_, C> {
        let DinicBuilder {
            vsize, capacities, ..
        } = self;
        Dinic {
            graph,
            capacities,
            work: vec![0; vsize],
            level: vec![0; vsize],
        }
    }
}
impl<C> Extend<(usize, usize, C)> for DinicBuilder<C>
where
    C: Zero + PartialOrd,
{
    fn extend<I: IntoIterator<Item = (usize, usize, C)>>(&mut self, iter: I) {
        for (from, to, cap) in iter {
            self.add_edge(from, to, cap)
        }
    }
}

#[derive(Debug, Clone)]
pub struct Dinic<'a, C> {
    graph: &'a BidirectionalSparseGraph,
    capacities: Vec<C>,
    // BFS queues grow from opposite ends. DFS reuses their storage for current arcs.
    work: Vec<u32>,
    level: Vec<u32>,
}
impl<'a, C> Dinic<'a, C>
where
    C: Copy + Zero + Ord + Bounded + Sub<Output = C> + AddAssign + SubAssign,
{
    pub fn builder(vsize: usize, esize_expect: usize) -> DinicBuilder<C> {
        DinicBuilder::new(vsize, esize_expect)
    }
    pub fn maximum_flow_limited(&mut self, s: usize, t: usize, limit: C) -> C {
        assert_ne!(s, t);
        let mut flow = C::zero();
        while flow < limit && self.bfs(s, t) {
            self.work.fill(0);
            flow += self.dfs(s, t, limit - flow);
        }
        flow
    }
    pub fn maximum_flow(&mut self, s: usize, t: usize) -> C {
        self.maximum_flow_limited(s, t, C::maximum())
    }
    pub fn minimum_cut(&mut self, s: usize) -> Vec<bool> {
        let mut visited = vec![false; self.graph.vertices_size()];
        visited[s] = true;
        self.work[0] = s as u32;
        let (mut head, mut tail) = (0, 1);
        while head < tail {
            let u = self.work[head] as usize;
            head += 1;
            for a in self.graph.neighbors(u) {
                if self.capacities[a.label] > C::zero() && !visited[a.to] {
                    visited[a.to] = true;
                    self.work[tail] = a.to as u32;
                    tail += 1;
                }
            }
        }
        visited
    }
    pub fn get_flow(&self, eid: usize) -> C {
        self.capacities[eid * 2 + 1]
    }
    pub fn change_edge(&mut self, eid: usize, cap: C, flow: C) {
        assert!(flow <= cap);
        self.capacities[eid * 2] = cap - flow;
        self.capacities[eid * 2 + 1] = flow;
    }
    fn bfs(&mut self, s: usize, t: usize) -> bool {
        self.level.fill(u32::MAX);
        self.level[s] = 0;
        self.level[t] = u32::MAX - 1;
        self.work[0] = s as u32;
        self.work[self.level.len() - 1] = t as u32;
        let (mut front, mut back) = (0..1, 0..1);
        while !front.is_empty() && !back.is_empty() {
            if front.len() <= back.len() {
                if self.expand::<false>(&mut front) {
                    return true;
                }
            } else if self.expand::<true>(&mut back) {
                return true;
            }
        }
        false
    }
    fn expand<const REV: bool>(&mut self, layer: &mut Range<usize>) -> bool {
        let last = self.work.len() - 1;
        let index = |i| if REV { last - i } else { i };
        let end = layer.end;
        for i in layer.start..end {
            let u = self.work[index(i)] as usize;
            let d = if REV {
                self.level[u] - 1
            } else {
                self.level[u] + 1
            };
            for a in self.graph.neighbors(u) {
                let level = self.level[a.to];
                if (level != u32::MAX && (level >= u32::MAX / 2) == REV)
                    || self.capacities[a.label ^ REV as usize] == C::zero()
                {
                    continue;
                }
                if level == u32::MAX {
                    self.level[a.to] = d;
                    self.work[index(layer.end)] = a.to as u32;
                    layer.end += 1;
                } else {
                    // At the first crossing, both frontiers already contain every shortest path.
                    return true;
                }
            }
        }
        layer.start = end;
        false
    }
    fn dfs(&mut self, s: usize, u: usize, upper: C) -> C {
        let mut res = C::zero();
        let level = self.level[u];
        let edges = self
            .graph
            .neighbors(u)
            .enumerate()
            .skip(self.work[u] as usize);
        for (i, a) in edges {
            if self.level[a.to] < level && self.capacities[a.label ^ 1] > C::zero() {
                let cap = (upper - res).min(self.capacities[a.label ^ 1]);
                let d = if a.to == s {
                    cap
                } else {
                    self.dfs(s, a.to, cap)
                };
                if d > C::zero() {
                    self.capacities[a.label ^ 1] -= d;
                    self.capacities[a.label] += d;
                    res += d;
                    if upper == res {
                        self.work[u] = i as u32;
                        return res;
                    }
                }
            }
        }
        self.level[u] = u32::MAX;
        res
    }
}

/// Returns the maximum s-t flow and the flow of each edge (from, to, lower, upper),
/// or `None` if no nonnegative s-t flow satisfies the bounds.
/// The sum of the lower bounds and the answer must fit in C.
/// For fixed supplies and demands or edge costs, use `NetworkSimplex`.
pub fn maximum_flow_with_lower_bounds<C>(
    n: usize,
    s: usize,
    t: usize,
    edges: impl IntoIterator<Item = (usize, usize, C, C)>,
) -> Option<(C, Vec<C>)>
where
    C: Copy + Zero + Ord + Bounded + Sub<Output = C> + AddAssign + SubAssign,
{
    assert_ne!(s, t);
    let edges = edges.into_iter();
    let m = edges.size_hint().0;
    let mut builder = DinicBuilder::new(n + 2, m + n + 1);
    let mut flows = Vec::with_capacity(m);
    let mut balance = vec![(C::zero(), C::zero()); n];
    for (u, v, lo, hi) in edges {
        assert!(C::zero() <= lo && lo <= hi);
        builder.add_edge(u, v, hi - lo);
        flows.push(lo);
        balance[u].0 += lo;
        balance[v].1 += lo;
    }
    let mut demand = C::zero();
    for (v, (outgoing, incoming)) in balance.into_iter().enumerate() {
        if outgoing < incoming {
            builder.add_edge(n, v, incoming - outgoing);
            demand += incoming - outgoing;
        } else if outgoing > incoming {
            builder.add_edge(v, n + 1, outgoing - incoming);
        }
    }
    builder.add_edge(t, s, C::maximum());
    let graph = builder.gen_graph();
    let mut flow = builder.build(&graph);
    if flow.maximum_flow_limited(n, n + 1, demand) != demand {
        return None;
    }
    // The reverse of t -> s contributes the initial feasible flow to this augmentation.
    let value = flow.maximum_flow(s, t);
    for (i, f) in flows.iter_mut().enumerate() {
        *f += flow.get_flow(i);
    }
    Some((value, flows))
}

impl UndirectedEdgeListGraph {
    /// Returns the edges (vertex, parent, weight) of a Gomory-Hu tree of an undirected graph.
    /// Removing any tree edge leaves the two sides of a minimum cut between its endpoints.
    /// `capacity` maps edge indices to capacities.
    /// Every pairwise minimum cut and twice every capacity must fit in C.
    pub fn gomory_hu_tree<C>(&self, capacity: impl Fn(usize) -> C) -> Vec<(usize, usize, C)>
    where
        C: Copy + Zero + Ord + Bounded + Sub<Output = C> + AddAssign + SubAssign,
    {
        let n = self.vertices_size();
        let mut builder = DinicBuilder::new(n, self.edges_size());
        for (i, &(u, v)) in self.edges().enumerate() {
            let c = capacity(i);
            assert!(c >= C::zero());
            builder.edges.push((u, v));
            builder.capacities.extend([c, c]);
        }
        let graph = builder.gen_graph();
        let mut flow = builder.build(&graph);
        let original = flow.capacities.clone();
        let mut parent = vec![0; n];
        let mut weight = vec![C::zero(); n];
        for s in 1..n {
            let t = parent[s];
            flow.capacities.copy_from_slice(&original);
            weight[s] = flow.maximum_flow(s, t);
            let side = flow.minimum_cut(s);
            for v in 1..n {
                if v != s && parent[v] == t && side[v] {
                    parent[v] = s;
                }
            }
            if side[parent[t]] {
                parent[s] = parent[t];
                parent[t] = s;
                weight.swap(s, t);
            }
        }
        (1..n).map(|v| (v, parent[v], weight[v])).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::Xorshift;

    #[test]
    fn maximum_flow() {
        let mut rng = Xorshift::default();
        for n in 2..=9 {
            for _ in 0..8192 {
                let edges: Vec<_> = (0..rng.random(0..=n * n))
                    .map(|_| (rng.random(0..n), rng.random(0..n), rng.random(0..=20i64)))
                    .collect();
                let mut builder = DinicBuilder::new(n, edges.len());
                builder.extend(edges.iter().copied());
                let graph = builder.gen_graph();
                let mut d = builder.build(&graph);
                let limit = rng.random(0..=40);
                let part = d.maximum_flow_limited(0, n - 1, limit);
                let value = part + d.maximum_flow(0, n - 1);
                assert_eq!(part, limit.min(value));
                // A saturated cut proves that the flow is maximum.
                let side = d.minimum_cut(0);
                assert!(side[0] && !side[n - 1]);
                let mut balance = vec![0; n];
                for (i, &(u, v, c)) in edges.iter().enumerate() {
                    let f = d.get_flow(i);
                    assert!((0..=c).contains(&f));
                    if side[u] != side[v] {
                        assert_eq!(f, if side[u] { c } else { 0 });
                    }
                    balance[u] += f;
                    balance[v] -= f;
                    d.change_edge(i, c, 0);
                }
                balance[0] -= value;
                balance[n - 1] += value;
                assert_eq!(balance, vec![0; n]);
                assert_eq!(d.maximum_flow(0, n - 1), value);
            }
        }
        let mut builder = DinicBuilder::new(2, 1);
        builder.add_edge(0, 1, u64::MAX);
        let graph = builder.gen_graph();
        let mut d = builder.build(&graph);
        d.change_edge(0, u64::MAX, 1);
        assert_eq!(d.maximum_flow(0, 1), u64::MAX - 1);
        assert_eq!(d.get_flow(0), u64::MAX);
    }

    #[test]
    fn lower_bounds() {
        let mut rng = Xorshift::default();
        for n in 2..=6 {
            for _ in 0..24_000 {
                let mut room = u8::MAX;
                let edges: Vec<_> = (0..rng.random(0..=8))
                    .map(|_| {
                        let wide = rng.gen_bool(0.1);
                        let lo = rng.random(0..=if wide { room } else { room.min(2) });
                        room -= lo;
                        let hi = if rng.gen_bool(0.2) {
                            rng.random(lo..=u8::MAX)
                        } else {
                            lo.saturating_add(rng.random(0..=2))
                        };
                        (rng.random(0..n), rng.random(0..n), lo, hi)
                    })
                    .collect();
                // Unless t -> s leaves a set, what must enter it has to fit in what can leave it.
                // The slack of a set separating s from t bounds the flow.
                let mut feasible = true;
                let mut best = i32::MAX;
                for set in (0..1usize << n).filter(|set| set & 1 != 0 || set >> (n - 1) == 0) {
                    let slack = edges
                        .iter()
                        .map(|&(u, v, lo, hi)| match (set >> u & 1, set >> v & 1) {
                            (1, 0) => i32::from(hi),
                            (0, 1) => -i32::from(lo),
                            _ => 0,
                        })
                        .sum();
                    feasible &= slack >= 0;
                    if set & 1 != 0 && set >> (n - 1) == 0 {
                        best = best.min(slack);
                    }
                }
                if feasible && best > i32::from(u8::MAX) {
                    continue;
                }
                let ans = maximum_flow_with_lower_bounds(n, 0, n - 1, edges.iter().copied());
                assert_eq!(
                    ans.as_ref().map(|s| i32::from(s.0)),
                    feasible.then_some(best)
                );
                if let Some((value, flows)) = ans {
                    assert_eq!(flows.len(), edges.len());
                    let mut net = vec![0; n];
                    for ((u, v, lo, hi), f) in edges.into_iter().zip(flows) {
                        assert!((lo..=hi).contains(&f));
                        net[u] += i32::from(f);
                        net[v] -= i32::from(f);
                    }
                    net[0] -= i32::from(value);
                    net[n - 1] += i32::from(value);
                    assert_eq!(net, vec![0; n]);
                }
            }
        }
    }

    #[test]
    fn gomory_hu() {
        let mut rng = Xorshift::default();
        for n in 0..=9usize {
            for _ in 0..1536 {
                let high = [3, 20, 127u8][rng.random(0..3usize)];
                let edges: Vec<_> = (0..rng.random(0..=n * n))
                    .map(|_| (rng.random(0..n), rng.random(0..n), rng.random(0..=high)))
                    .collect();
                let cuts: Vec<u32> = (0usize..1 << n)
                    .map(|mask| {
                        edges
                            .iter()
                            .filter(|&&(u, v, _)| (mask >> u ^ mask >> v) & 1 != 0)
                            .map(|e| u32::from(e.2))
                            .sum()
                    })
                    .collect();
                let minimum_cut = |s, t| {
                    (0..cuts.len())
                        .filter(|mask| (mask >> s ^ mask >> t) & 1 != 0)
                        .map(|mask| cuts[mask])
                        .min()
                        .unwrap()
                };
                if (0..n).any(|s| (0..s).any(|t| minimum_cut(s, t) > u32::from(u8::MAX))) {
                    continue;
                }
                let tree =
                    UndirectedEdgeListGraph::from_edges(n, edges.iter().map(|&(u, v, _)| (u, v)))
                        .gomory_hu_tree(|i| edges[i].2);
                assert_eq!(tree.len(), n.saturating_sub(1));
                for (i, &(s, t, w)) in tree.iter().enumerate() {
                    assert_eq!(s, i + 1);
                    let mut side = 1usize << s;
                    for _ in 1..n {
                        for &(u, v, _) in &tree {
                            if (u, v) != (s, t) && (side >> u | side >> v) & 1 != 0 {
                                side |= 1 << u | 1 << v;
                            }
                        }
                    }
                    assert_eq!(side >> t & 1, 0);
                    assert_eq!(u32::from(w), cuts[side]);
                    assert_eq!(cuts[side], minimum_cut(s, t));
                }
            }
        }
    }
}
