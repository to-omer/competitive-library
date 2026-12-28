use super::{
    DirectedEdgeListGraph, PersistentMeldableHeap, PersistentMeldableHeapVersion, RadixHeapU64,
};

impl DirectedEdgeListGraph {
    /// Up to `k` walk lengths in nondecreasing order, counting distinct edge
    /// sequences, including the empty walk if `source == target`. Only lengths
    /// representable by `u64` are returned. The weight argument takes an edge ID.
    pub fn k_shortest_walk<W>(
        &self,
        source: usize,
        target: usize,
        k: usize,
        weight: impl Fn(usize) -> W,
    ) -> Vec<u64>
    where
        W: Copy + Default + Into<u64>,
    {
        if k == 0 {
            return Vec::new();
        }
        let n = self.vertices_size();
        let mut vertices = vec![Vertex::default(); n];
        let m = self.edges_size();
        let mut offset = vec![0u32; n + 1];
        for &(u, v) in self.edges() {
            vertices[u].degree += 1;
            offset[v] += 1;
        }
        let mut p = 0;
        for x in &mut offset {
            p += *x;
            *x = p;
        }
        let mut incoming = vec![(0u32, W::default()); m];
        for (i, &(u, v)) in self.edges().enumerate() {
            offset[v] -= 1;
            incoming[offset[v] as usize] = (u as u32, weight(i));
        }
        let mut queue = RadixHeapU64::new();
        queue.push(0, target as u32);
        vertices[target].parent = target as u32 + 1;
        let mut branches = 0;
        let mut begin = 0u32;
        for x in &mut vertices {
            branches += usize::from(x.degree > 1);
            x.side = begin;
            x.end = begin;
            begin += x.degree;
        }
        let mut sidetracks = vec![(0u64, 0u32); m];
        while let Some((d, v)) = queue.pop() {
            if vertices[v as usize].dist != d {
                continue;
            }

            for &(u, w) in &incoming[offset[v as usize] as usize..offset[v as usize + 1] as usize] {
                let x = &mut vertices[u as usize];
                if let Some(mut cost) = d.checked_add(w.into()) {
                    let mut to = v + 1;
                    if x.parent == 0 || cost < x.dist {
                        std::mem::swap(&mut x.dist, &mut cost);
                        std::mem::swap(&mut x.parent, &mut to);
                        queue.push(x.dist, u);
                    }
                    // Each losing relaxation is one non-tree edge, even on ties.
                    if to != 0 {
                        sidetracks[x.end as usize] = (cost, to - 1);
                        x.end += 1;
                    }
                }
            }
        }
        if vertices[source].parent == 0 {
            return Vec::new();
        }
        let first = vertices[source].dist;

        // A branching vertex can copy a logarithmic spine of the parent heap.
        let extra = branches * m.checked_ilog2().unwrap_or_default() as usize;
        let mut heaps = PersistentMeldableHeap::with_capacity(m + extra);
        let mut roots = vec![heaps.base(); n];
        let mut path = Vec::new();

        // Build only the heaps on requested suffixes of the shortest-path tree.
        let root = |mut v: usize, heaps: &mut PersistentMeldableHeap<u64, u32>| {
            let mut heap = loop {
                // The parent is needed only until the heap is built.
                let parent = vertices[v].parent;
                if parent == 0 {
                    break roots[v];
                }
                vertices[v].parent = 0;
                path.push(v);
                v = parent as usize - 1;
            };
            while let Some(u) = path.pop() {
                let x = &vertices[u];
                if x.side < x.end {
                    let own = heaps.heapify(
                        sidetracks[x.side as usize..x.end as usize]
                            .iter()
                            .map(|&(cost, to)| (cost - x.dist, to)),
                    );
                    heap = heaps.meld(heap, own);
                }
                roots[u] = heap;
            }
            heap
        };
        enumerate(first, k, source, &mut heaps, root)
    }
}

#[derive(Clone, Copy, Default)]
struct Vertex {
    dist: u64,
    degree: u32,
    parent: u32,
    side: u32,
    end: u32,
}

// Replacing the final sidetrack or appending one never lowers the cost.
// This lets us expand a whole radix interval before sorting its lengths.
fn enumerate(
    first: u64,
    k: usize,
    source: usize,
    heaps: &mut PersistentMeldableHeap<u64, u32>,
    mut root: impl FnMut(usize, &mut PersistentMeldableHeap<u64, u32>) -> PersistentMeldableHeapVersion,
) -> Vec<u64> {
    let mut bins: [Vec<_>; 64] = std::array::from_fn(|_| Vec::new());
    let mut result = vec![first];
    let mut pending = Vec::new();
    let heap = root(source, heaps);
    if let Some((&extra, _)) = heaps.peek(heap)
        && let Some(cost) = first.checked_add(extra)
    {
        pending.push((cost, heap));
    }
    let mut last = first;
    let mut used = 0u64;
    let mut shift = 0;
    let mut exact = false;
    let mut batch = Vec::new();
    while result.len() < k {
        let low = result.len();
        let original = pending.len();
        let mut pos = 0;
        while pos < pending.len() && result.len() < k {
            let (d, heap) = pending[pos];
            pos += 1;
            result.push(d);
            let ((&extra, &to), left, right) = heaps.split_min(heap).unwrap();
            let next = root(to as usize, heaps);
            for (heap, prefix) in [(left, d - extra), (right, d - extra), (next, d)] {
                if let Some((&extra, _)) = heaps.peek(heap)
                    && let Some(cost) = prefix.checked_add(extra)
                {
                    let b = 64 - (cost ^ last).leading_zeros();
                    if b <= shift {
                        pending.push((cost, heap));
                    } else {
                        bins[b as usize - 1].push((cost, heap));
                        used |= 1 << (b - 1);
                    }
                }
            }
        }
        if shift != 0 && pending.len() > pos {
            // The k-th length is inside this interval, so later bins are never read.
            // Replay just its original roots at full precision.
            result.truncate(low);
            pending.truncate(original);
            std::mem::swap(&mut batch, &mut pending);
            shift = 0;
            exact = true;
        } else {
            if shift != 0 {
                result[low..].sort_unstable();
            }
            pending.clear();
            if used == 0 || result.len() == k {
                break;
            }
            let b = used.trailing_zeros() + 1;
            used &= used - 1;
            std::mem::swap(&mut batch, &mut bins[b as usize - 1]);
            // Keep five significant bits of the excess, within this bucket.
            shift = if !exact && batch.len() < k - result.len() {
                (64u32 - (batch[0].0 - first).leading_zeros())
                    .saturating_sub(5)
                    .min(b - 1)
            } else {
                0
            };
        }
        last = batch.iter().map(|e| e.0).min().unwrap();
        for (cost, heap) in batch.drain(..) {
            let b = 64 - (cost ^ last).leading_zeros();
            if b <= shift {
                pending.push((cost, heap));
            } else {
                bins[b as usize - 1].push((cost, heap));
                used |= 1 << (b - 1);
            }
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::Xorshift;
    use std::{cmp::Reverse, collections::BinaryHeap};

    #[test]
    fn walk_lengths() {
        let mut rng = Xorshift::default();
        for (trial, n) in (1usize..=12).cycle().take(12000).enumerate() {
            let m = match trial / 12 {
                0 => 0,
                1 => 4 * n,
                _ => rng.random(0..=4 * n),
            };
            let mut edges = Vec::new();
            let mut weights = Vec::new();
            for i in 0..m {
                edges.push(if i < n - 1 {
                    (i, i + 1)
                } else {
                    (rng.random(0..n), rng.random(0..n))
                });
                let values = [0, 1, u64::MAX, 1 << 63, rng.rand(1 << 20)];
                weights.push(if trial == 12 {
                    values[i]
                } else {
                    values[rng.random(0usize..5)]
                });
            }
            let graph = DirectedEdgeListGraph::from_edges(n, edges);
            let k = trial % 65;
            for (s, t) in [(0, n - 1), (n - 1, 0), (0, 0)] {
                let mut heap = BinaryHeap::from([Reverse((0u64, s))]);
                let mut count = vec![0; n];
                let mut expected = Vec::new();
                while let Some(Reverse((d, u))) = heap.pop() {
                    if count[u] == k {
                        continue;
                    }
                    count[u] += 1;
                    if u == t {
                        expected.push(d);
                        if expected.len() == k {
                            break;
                        }
                    }
                    for (&(a, b), &w) in graph.edges().zip(&weights) {
                        if u == a
                            && let Some(nd) = d.checked_add(w)
                        {
                            heap.push(Reverse((nd, b)));
                        }
                    }
                }
                assert_eq!(graph.k_shortest_walk(s, t, k, |i| weights[i]), expected);
            }
        }
    }
}
