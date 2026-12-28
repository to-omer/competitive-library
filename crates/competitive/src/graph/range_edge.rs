use super::{DirectedSparseGraph, dyadic_ranges};
use std::ops::Range;

impl DirectedSparseGraph {
    /// Adds an arc of the given weight for every pair in each (from, to) range.
    /// Returns a graph with auxiliary vertices and weights indexed by edge ID.
    /// Use the path identity for `identity` (zero for additive distances).
    /// The first `n` vertices are the original ones. Keep just those vertices
    /// in `path_to` to recover a path. Uses O(n + m log n) space for m ranges.
    pub fn from_range_edges<T>(
        n: usize,
        edges: impl IntoIterator<Item = (Range<usize>, Range<usize>, T)>,
        identity: T,
    ) -> (Self, Vec<T>)
    where
        T: Clone,
    {
        let mut arcs = Vec::new();
        let mut weights = Vec::new();
        let mut add = |u, v, w: &T| {
            arcs.push((u, v));
            weights.push(w.clone());
        };
        // The two trees share their leaves. One leads up from sources,
        // the other down to destinations.
        let up = |i| if i >= n { i - n } else { n + i - 1 };
        let down = |i| if i >= n { i - n } else { 2 * n + i - 2 };
        for i in 2..2 * n {
            add(up(i), up(i / 2), &identity);
            add(down(i / 2), down(i), &identity);
        }
        // The leaves are n..2n, and an aligned range of 2^h of them is the subtree of one node.
        let cover = |range: Range<usize>| {
            dyadic_ranges((n + range.start) as u64..(n + range.end) as u64)
                .map(|x| (x.start >> (x.end - x.start).ilog2()) as usize)
        };
        let mut size = n + 2 * n.saturating_sub(1);
        let edges = edges.into_iter();
        let levels = n.next_power_of_two().ilog2() as usize;
        let mut cache = if edges.size_hint().0 >= 4 * n {
            vec![[0; 2]; n * levels]
        } else {
            Vec::new()
        };
        for (from, to, w) in edges {
            if from.is_empty() || to.is_empty() {
                continue;
            }
            let via = size;
            size += 1;
            for (side, range) in [from, to].into_iter().enumerate() {
                let node = |i| if side == 0 { up(i) } else { down(i) };
                let cost = if side == 0 { &identity } else { &w };
                let mut link = |v, u, w: &T| {
                    if side == 0 {
                        add(v, u, w)
                    } else {
                        add(u, v, w)
                    }
                };
                if cache.is_empty() || range.len() == 1 {
                    cover(range).for_each(|i| link(node(i), via, cost));
                    continue;
                }
                // The highest differing bit splits the interval into a suffix and
                // a prefix. Each half is determined by its outer endpoint and level.
                let (l, r) = (range.start, range.end - 1);
                let level = (l ^ r).ilog2() as usize;
                let mid = (r >> level) << level;
                for (x, half) in [(l, l..mid), (r, mid..r + 1)] {
                    let id = &mut cache[n * level + x][side];
                    let v = if half.len() == 1 {
                        x
                    } else {
                        if *id == 0 {
                            *id = size as u32;
                            cover(half).for_each(|i| link(node(i), size, &identity));
                            size += 1;
                        }
                        *id as usize
                    };
                    link(v, via, cost);
                }
            }
        }
        (Self::from_edges(size, arcs), weights)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{graph::ShortestPathExt, tools::Xorshift};

    #[test]
    fn range_edges() {
        let mut rng = Xorshift::default();
        for (n, m) in (0usize..=20)
            .flat_map(|n| [(n, n), (n, 4 * n)])
            .cycle()
            .take(4800)
        {
            let mut edges = Vec::new();
            if n > 0 {
                edges.extend([(0..0, 0..n, 1), (0..n, 0..0, 2), (0..1, 0..1, 0)]);
                if n > 1 {
                    edges.extend([(0..1, 1..n, 8), (0..1, 1..n, 7)]);
                }
            }
            let interval = |rng: &mut Xorshift| {
                let a = rng.random(0..=n);
                let b = rng.random(0..=n);
                a.min(b)..a.max(b)
            };
            for _ in 0..m {
                edges.push((interval(&mut rng), interval(&mut rng), rng.rand(20)));
            }

            let mut arcs = vec![vec![u64::MAX; n]; n];
            for (from, to, w) in &edges {
                for u in from.clone() {
                    for v in to.clone() {
                        arcs[u][v] = arcs[u][v].min(*w);
                    }
                }
            }
            let (g, w) = DirectedSparseGraph::from_range_edges(n, edges, 0);
            let mut dist = arcs.clone();
            for (u, row) in dist.iter_mut().enumerate() {
                row[u] = 0;
            }
            for k in 0..n {
                let pivot = dist[k].clone();
                for row in &mut dist {
                    let d = row[k];
                    for (x, &y) in row.iter_mut().zip(&pivot) {
                        *x = (*x).min(d.saturating_add(y));
                    }
                }
            }
            for (s, row) in dist.iter().enumerate() {
                let sp = g
                    .standard_sp_additive()
                    .with_parent()
                    .dijkstra([s], |i| w[i]);
                assert_eq!(&sp.dist[..n], row);
                for (v, &d) in row.iter().enumerate() {
                    let path = sp.path_to(&g, v);
                    assert_eq!(path.is_some(), d != u64::MAX);
                    if let Some(mut p) = path {
                        p.retain(|&x| x < n);
                        assert_eq!((p[0], p[p.len() - 1]), (s, v));
                        assert_eq!(p.windows(2).map(|e| arcs[e[0]][e[1]]).sum::<u64>(), d);
                    }
                }
            }
        }
    }
}
