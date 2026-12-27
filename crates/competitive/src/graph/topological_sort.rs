use super::{
    DirectedEdgeListGraph, DirectedGraph, VertexMap,
    packed_neighbors::{NeighborBlocks, PackedNeighbors},
};
use std::iter::from_fn;

pub trait TopologicalSortExt: DirectedGraph {
    /// Reuses this graph's adjacency lists. Returns the vertices not reachable
    /// from any cycle, in topological order.
    fn topological_sort(&self) -> Vec<Self::Vertex>
    where
        Self: VertexMap<usize>,
    {
        let mut indegree = self.construct_vmap(|| 0);
        for u in self.vertices() {
            for neighbor in self.neighbors(u) {
                *self.vmap_get_mut(&mut indegree, neighbor.to) += 1;
            }
        }
        let mut order = Vec::with_capacity(self.vsize());
        order.extend(
            self.vertices()
                .filter(|&u| *self.vmap_get(&indegree, u) == 0),
        );
        let mut head = 0;
        while head < order.len() {
            let u = order[head];
            head += 1;
            for neighbor in self.neighbors(u) {
                let indegree = self.vmap_get_mut(&mut indegree, neighbor.to);
                *indegree -= 1;
                if *indegree == 0 {
                    order.push(neighbor.to);
                }
            }
        }
        order
    }
}

impl<G> TopologicalSortExt for G where G: DirectedGraph + ?Sized {}

impl DirectedEdgeListGraph {
    /// Topologically orders the vertices not reachable from any cycle.
    /// Faster than building a `SparseGraph` for [`TopologicalSortExt`].
    pub fn topological_sort(&self) -> Vec<u32> {
        let n = self.vertices_size();
        let m = self.edges_size();
        let words = n.div_ceil(64);
        if m >= n.saturating_mul(words.max(5)) {
            let mut predecessors = vec![0u64; words * n];
            for &(u, v) in self.edges() {
                predecessors[v * words + u / 64] |= 1u64 << (u % 64);
            }
            let mut remaining = vec![u64::MAX; words];
            let mut seen = vec![false; n];
            let mut path = Vec::new();
            let mut order = Vec::with_capacity(n);
            for root in 0..n {
                if seen[root] {
                    continue;
                }
                seen[root] = true;
                let (mut v, mut i) = (root, 0);
                loop {
                    if i == words {
                        remaining[v / 64] &= !(1u64 << (v % 64));
                        order.push(v as u32);
                        let Some(parent) = path.pop() else { break };
                        (v, i) = parent;
                        continue;
                    }
                    let bits = predecessors[v * words + i] & remaining[i];
                    if bits == 0 {
                        i += 1;
                        continue;
                    }
                    let u = i * 64 + bits.trailing_zeros() as usize;
                    // A seen, unreported predecessor lies on a cycle or depends
                    // on one. Every vertex on this path must remain unreported.
                    if seen[u] {
                        path.clear();
                        break;
                    }
                    seen[u] = true;
                    path.push((v, i));
                    (v, i) = (u, 0);
                }
            }
            order
        } else if m >= 5 * n {
            let mut blocks = NeighborBlocks::new(n, m);
            let mut ends = vec![0; n];
            let mut indegree = vec![0; n];
            for &(u, v) in self.edges() {
                indegree[v] += 1;
                blocks.push(&mut ends[u], v as u32);
            }
            kahn::<true, _>(indegree, |u| {
                let (mut end, blocks) = (ends[u], &blocks);
                from_fn(move || (end != 0).then(|| blocks.block(&mut end)))
                    .flatten()
                    .copied()
            })
        } else {
            let mut rows = vec![PackedNeighbors::default(); n];
            let mut overflow = Vec::with_capacity(m / 2);
            let mut indegree = vec![0; n];
            for &(u, v) in self.edges() {
                indegree[v] += 1;
                rows[u].push(v, n, &mut overflow);
            }
            kahn::<false, _>(indegree, |u| {
                let (mut row, overflow) = (rows[u], &overflow);
                from_fn(move || row.next(n, overflow).map(|v| v - 1))
            })
        }
    }
}

fn kahn<const DENSE: bool, I>(mut indegree: Vec<u32>, neighbors: impl Fn(usize) -> I) -> Vec<u32>
where
    I: Iterator<Item = u32>,
{
    let n = indegree.len();
    let mut order = vec![0; n];
    let mut tail = 0;
    for (u, &d) in indegree.iter().enumerate() {
        order[tail] = u as u32;
        tail += usize::from(d == 0);
    }
    let mut head = 0;
    while head < tail && tail < n {
        let u = order[head] as usize;
        head += 1;
        for v in neighbors(u) {
            let d = &mut indegree[v as usize];
            *d -= 1;
            // A remaining edge still contributes to its target's degree, so tail < n.
            if !DENSE || *d == 0 {
                order[tail] = v;
                tail += usize::from(*d == 0);
            }
        }
    }
    order.truncate(tail);
    order
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        graph::{DirectedSparseGraph, UsizeGraph},
        rand,
        tools::Xorshift,
    };

    #[test]
    fn test_topological_sort() {
        let mut rng = Xorshift::default();
        for i in 0..100_000 {
            let n: usize = rng.random(if i % 200 == 0 { 321..=400 } else { 0..=8 });
            let mut order: Vec<_> = (0..n).collect();
            rng.shuffle(&mut order);
            // From 321 vertices on, the representation changes at 5n and 6n or 7n edges.
            rand!(
                rng, band: 0..3usize, m: [0, 5, 7][band] * n..=[5, 7, 12][band] * n,
                pairs: [(0..n, 0..n); m], limit: 0..=n, k: 0..=limit, extra: [(0..n, 0..n); k],
            );
            let edges: Vec<_> = pairs
                .into_iter()
                .filter(|(a, b)| a != b)
                .map(|(a, b)| (order[a.min(b)], order[a.max(b)]))
                .chain(extra)
                .collect();
            let mut adjacency = vec![vec![]; n];
            for &(u, v) in &edges {
                adjacency[u].push(v);
            }
            let sparse = DirectedSparseGraph::from_edges(n, edges.clone());
            let closure = UsizeGraph::new(n, |u: usize| adjacency[u].iter().map(|&v| (v, ())));
            let direct =
                DirectedEdgeListGraph::from_edges(n, edges.iter().copied()).topological_sort();
            for order in [
                sparse.topological_sort(),
                closure.topological_sort(),
                direct.into_iter().map(|v| v as usize).collect(),
            ] {
                let mut position = vec![None; n];
                for (i, vertex) in order.into_iter().enumerate() {
                    assert!(position[vertex].replace(i).is_none());
                }
                let mut blocked = vec![false; n];
                for &(u, v) in &edges {
                    blocked[v] |= position[u].is_none();
                    assert!(position[v].is_none() || position[u] < position[v]);
                }
                // Following unreported predecessors backwards ends in a cycle.
                for (blocked, position) in blocked.into_iter().zip(position) {
                    assert_eq!(blocked, position.is_none());
                }
            }
        }
    }
}
