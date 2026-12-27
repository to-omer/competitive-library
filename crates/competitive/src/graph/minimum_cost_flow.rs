use super::{BidirectionalSparseGraph, Graph};
use std::{cmp::Reverse, collections::BinaryHeap};

#[derive(Debug, Clone)]
pub struct PrimalDualBuilder {
    vsize: usize,
    edges: Vec<(usize, usize)>,
    capacities: Vec<u64>,
    costs: Vec<i64>,
    has_negedge: bool,
}
impl PrimalDualBuilder {
    pub fn new(vsize: usize, esize_expect: usize) -> Self {
        Self {
            vsize,
            edges: Vec::with_capacity(esize_expect),
            capacities: Vec::with_capacity(esize_expect * 2),
            costs: Vec::with_capacity(esize_expect * 2),
            has_negedge: false,
        }
    }
    pub fn add_edge(&mut self, from: usize, to: usize, cap: u64, cost: i64) {
        self.edges.push((from, to));
        self.capacities.push(cap);
        self.capacities.push(0);
        self.has_negedge |= cost < 0;
        self.costs.push(cost);
        self.costs.push(-cost);
    }
    pub fn gen_graph(&mut self) -> BidirectionalSparseGraph {
        let edges = std::mem::take(&mut self.edges);
        BidirectionalSparseGraph::from_edges(self.vsize, edges)
    }
    pub fn build(self, graph: &BidirectionalSparseGraph) -> PrimalDual<'_> {
        let PrimalDualBuilder {
            vsize,
            capacities,
            costs,
            has_negedge,
            ..
        } = self;
        PrimalDual {
            graph,
            capacities,
            costs,
            potential: std::iter::repeat_n(0, vsize).collect(),
            dist: Vec::with_capacity(vsize),
            prev_vertex: std::iter::repeat_n(0, vsize).collect(),
            prev_edge: std::iter::repeat_n(0, vsize).collect(),
            has_negedge,
            queue: BinaryHeap::new(),
        }
    }
}
impl Extend<(usize, usize, u64, i64)> for PrimalDualBuilder {
    fn extend<T: IntoIterator<Item = (usize, usize, u64, i64)>>(&mut self, iter: T) {
        for (from, to, cap, cost) in iter {
            self.add_edge(from, to, cap, cost)
        }
    }
}

/// Minimum-cost s-t flow, optionally limited or augmented in several calls.
/// Requires no negative-cost cycle. Prefer this when few augmentations suffice,
/// or the attainable flow is unknown. For a prescribed flow with many paths,
/// lower bounds, or negative cycles, use `NetworkSimplex`.
#[derive(Debug)]
pub struct PrimalDual<'a> {
    graph: &'a BidirectionalSparseGraph,
    capacities: Vec<u64>,
    costs: Vec<i64>,
    potential: Vec<i64>,
    dist: Vec<i64>,
    prev_vertex: Vec<usize>,
    prev_edge: Vec<usize>,
    has_negedge: bool,
    queue: BinaryHeap<(Reverse<i64>, usize)>,
}
impl PrimalDual<'_> {
    pub fn builder(vsize: usize, esize_expect: usize) -> PrimalDualBuilder {
        PrimalDualBuilder::new(vsize, esize_expect)
    }
    fn bellman_ford(&mut self, s: usize) {
        self.potential.clear();
        self.potential.resize(self.graph.vertices_size(), i64::MAX);
        self.potential[s] = 0;
        for _ in 1..self.graph.vertices_size() {
            let mut end = true;
            for u in self.graph.vertices() {
                if self.potential[u] == i64::MAX {
                    continue;
                }
                for a in self.graph.neighbors(u) {
                    if self.capacities[a.label] == 0 {
                        continue;
                    }
                    let ncost = self.potential[u].saturating_add(self.costs[a.label]);
                    if self.potential[a.to] > ncost {
                        self.potential[a.to] = ncost;
                        end = false;
                    }
                }
            }
            if end {
                break;
            }
        }
    }
    fn dijkstra(&mut self, s: usize, t: usize) -> bool {
        self.dist.clear();
        self.dist.resize(self.graph.vertices_size(), i64::MAX);
        self.dist[s] = 0;
        self.queue.clear();
        self.queue.push((Reverse(0), s));
        while let Some((Reverse(d), u)) = self.queue.pop() {
            if d >= self.dist[t] {
                break;
            }
            if self.dist[u] < d {
                continue;
            }
            for a in self.graph.neighbors(u) {
                if self.capacities[a.label] == 0 {
                    continue;
                }
                let ncost = (d.saturating_add(self.costs[a.label]))
                    .saturating_add(self.potential[u].saturating_sub(self.potential[a.to]));
                if self.dist[a.to] > ncost {
                    debug_assert!(ncost >= d);
                    self.dist[a.to] = ncost;
                    self.prev_vertex[a.to] = u;
                    self.prev_edge[a.to] = a.label;
                    self.queue.push((Reverse(ncost), a.to));
                }
            }
        }
        self.dist[t] != i64::MAX
    }
    /// Return (flow, cost).
    pub fn minimum_cost_flow_limited(&mut self, s: usize, t: usize, limit: u64) -> (u64, i64) {
        self.augment(s, t, limit, |_, _, _| {})
    }
    /// Return (flow, cost).
    pub fn minimum_cost_flow(&mut self, s: usize, t: usize) -> (u64, i64) {
        self.minimum_cost_flow_limited(s, t, u64::MAX)
    }
    pub fn get_flow(&self, eid: usize) -> u64 {
        self.capacities[eid * 2 + 1]
    }
    /// Sends up to `limit` more units.
    /// Returns the breakpoints (flow, cost) of the minimum cost curve.
    /// Each call starts at (0, 0) and counts only its additional flow and cost.
    /// Consecutive segments have strictly increasing unit costs, which may be negative.
    pub fn minimum_cost_slope(&mut self, s: usize, t: usize, limit: u64) -> Vec<(u64, i64)> {
        let mut points = vec![(0, 0)];
        let mut previous = None;
        self.augment(s, t, limit, |flow, cost, unit| {
            if previous == Some(unit) {
                points.pop();
            }
            points.push((flow, cost));
            previous = Some(unit);
        });
        points
    }
    fn augment(
        &mut self,
        s: usize,
        t: usize,
        limit: u64,
        mut visit: impl FnMut(u64, i64, i64),
    ) -> (u64, i64) {
        let mut flow = 0;
        let mut cost = 0;
        if self.has_negedge {
            self.bellman_ford(s);
        }
        while flow < limit && self.dijkstra(s, t) {
            let shortest = self.dist[t];
            for (p, d) in self.potential.iter_mut().zip(self.dist.iter()) {
                *p = p.saturating_add((*d).min(shortest));
            }
            let mut f = limit - flow;
            let mut v = t;
            while v != s {
                f = f.min(self.capacities[self.prev_edge[v]]);
                v = self.prev_vertex[v];
            }
            flow += f;
            let unit = self.potential[t] - self.potential[s];
            cost += f as i64 * unit;
            visit(flow, cost, unit);
            let mut v = t;
            while v != s {
                self.capacities[self.prev_edge[v]] -= f;
                self.capacities[self.prev_edge[v] ^ 1] += f;
                v = self.prev_vertex[v];
            }
        }
        (flow, cost)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::Xorshift;

    #[test]
    fn minimum_cost_flow() {
        let mut rng = Xorshift::default();
        for n in 2..=6 {
            for _ in 0..24_000 {
                let spread = [0, 5][rng.random(0..2usize)];
                let potential: Vec<i64> = (0..n).map(|_| rng.random(-spread..=spread)).collect();
                // Rerouting flow over a used edge needs these five edges, which are rare otherwise.
                let detour = [(0, 1), (1, 2), (2, n - 1), (0, 2), (1, n - 1)];
                let fixed = if n >= 4 && rng.gen_bool(0.1) { 5 } else { 0 };
                let edges: Vec<_> = (0..rng.random(fixed..=8))
                    .map(|i| {
                        let (u, v) = if i < fixed {
                            detour[i]
                        } else {
                            rng.random((0..n, 0..n))
                        };
                        let cost = rng.random(0..=4i64) + potential[v] - potential[u];
                        (u, v, rng.random(u64::from(i < fixed)..=2), cost)
                    })
                    .collect();
                let limit = rng.random(0..=4u64);
                let mut best = [i64::MAX; 17];
                let count: u64 = edges.iter().map(|e| e.2 + 1).product();
                for mut code in 0..count {
                    let mut net = [0; 6];
                    let mut cost = 0;
                    for &(u, v, cap, c) in &edges {
                        let f = (code % (cap + 1)) as i64;
                        code /= cap + 1;
                        net[u] += f;
                        net[v] -= f;
                        cost += f * c;
                    }
                    if net[0] >= 0 && net[1..n - 1].iter().all(|&x| x == 0) {
                        let value = &mut best[net[0] as usize];
                        *value = (*value).min(cost);
                    }
                }
                let mut builder = PrimalDual::builder(n, edges.len());
                builder.extend(edges.iter().copied());
                let graph = builder.gen_graph();
                let maximum = best.iter().rposition(|&c| c != i64::MAX).unwrap() as u64;
                let mut slope = builder.clone().build(&graph);
                let mut base = 0;
                for bound in [limit, 1, u64::MAX] {
                    let end = bound.saturating_add(base).min(maximum);
                    let points = slope.minimum_cost_slope(0, n - 1, bound);
                    assert_eq!(points[0], (0, 0));
                    assert_eq!(points.last().unwrap().0, end - base);
                    let mut previous = i64::MIN;
                    for &[(x, a), (y, b)] in points.array_windows() {
                        assert!(x < y);
                        let unit = (b - a) / (y - x) as i64;
                        assert!(previous < unit);
                        previous = unit;
                        for f in x..=y {
                            assert_eq!(
                                a + (f - x) as i64 * unit,
                                best[(base + f) as usize] - best[base as usize]
                            );
                        }
                        assert_eq!(b - a, (y - x) as i64 * unit);
                    }
                    base = end;
                }
                let mut solver = builder.build(&graph);
                let (f, c) = solver.minimum_cost_flow_limited(0, n - 1, limit);
                assert_eq!(f, limit.min(maximum));
                assert_eq!(c, best[f as usize]);
                let (g, d) = solver.minimum_cost_flow(0, n - 1);
                assert_eq!(f + g, maximum);
                assert_eq!(c + d, best[maximum as usize]);
                let mut net = vec![0; n];
                let mut cost = 0;
                for (i, (u, v, cap, w)) in edges.into_iter().enumerate() {
                    let flow = solver.get_flow(i);
                    assert_eq!(solver.capacities[2 * i] + flow, cap);
                    net[u] += flow as i64;
                    net[v] -= flow as i64;
                    cost += flow as i64 * w;
                }
                net[0] -= (f + g) as i64;
                net[n - 1] += (f + g) as i64;
                assert_eq!(net, vec![0; n]);
                assert_eq!(cost, c + d);
            }
        }
    }
}
