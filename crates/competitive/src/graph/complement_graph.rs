use super::{UndirectedEdgeListGraph, packed_neighbors::PackedNeighbors};

impl UndirectedEdgeListGraph {
    /// Connected components of the complement of a simple graph, in O(n + m) time.
    pub fn complement_connected_components(&self) -> Vec<Vec<u32>> {
        let mut search = ComplementSearch::new(self);
        let mut components = Vec::new();
        search.reset();
        while let Some(&i) = search.active.last() {
            let root = i as u32 * 64 + search.unseen[i].trailing_zeros();
            search.unseen[i] &= search.unseen[i] - 1;
            let mut queue = vec![root];
            search.traverse(&mut queue, |_, _| {});
            components.push(queue);
        }
        components
    }

    /// BFS distances in the complement of a simple graph, in O(n + m) time.
    /// Unreachable vertices have distance `u32::MAX`.
    pub fn complement_bfs_distance(&self, source: usize) -> Vec<u32> {
        let mut search = ComplementSearch::new(self);
        let mut dist = vec![u32::MAX; self.vertices_size()];
        search.distances(source, &mut dist, &mut Vec::new());
        dist
    }

    /// Visits each unordered pair at complement distance at least two once,
    /// including unreachable pairs (`u32::MAX`). For a simple graph this takes
    /// O((n + m)(1 + m/n)) time and O(n + m) space.
    pub fn for_each_complement_distance(&self, mut visit: impl FnMut(usize, usize, u32)) {
        let n = self.vertices_size();
        let mut degree = vec![0u32; n];
        for &(u, v) in self.edges() {
            degree[u] += 1;
            degree[v] += 1;
        }
        // Two vertices of degree below n/2 have a common complement neighbor
        // if adjacent in the original graph. Only O(m/n) sources remain.
        let low = |v: usize| degree[v] < n.div_ceil(2) as u32;
        for &(u, v) in self.edges() {
            if low(u) && low(v) {
                visit(u, v, 2);
            }
        }
        let mut sources = self.vertices().filter(|&u| !low(u)).peekable();
        if sources.peek().is_none() {
            return;
        }
        let mut search = ComplementSearch::new(self);
        let mut dist = vec![u32::MAX; n];
        let mut queue = Vec::with_capacity(n);
        for u in sources {
            search.distances(u, &mut dist, &mut queue);
            for (v, &d) in dist.iter().enumerate() {
                if d >= 2 && (u < v || low(v)) {
                    visit(u, v, d);
                }
            }
        }
    }
}

struct ComplementSearch {
    n: usize,
    rows: Vec<PackedNeighbors>,
    overflow: Vec<PackedNeighbors>,
    masks: Vec<u64>,
    unseen: Vec<u64>,
    active: Vec<usize>,
}

impl ComplementSearch {
    fn new(graph: &UndirectedEdgeListGraph) -> Self {
        let n = graph.vertices_size();
        let words = n.div_ceil(64);
        let mut rows = Vec::new();
        let mut overflow = Vec::new();
        let mut masks;
        // Materialize every row only if it fits in linear space.
        if n * words <= graph.edges_size() {
            masks = vec![0u64; n * words];
            for &(u, v) in graph.edges() {
                masks[u * words + v / 64] |= 1 << (v % 64);
                masks[v * words + u / 64] |= 1 << (u % 64);
            }
        } else {
            masks = vec![0; words];
            rows.resize(n, PackedNeighbors::default());
            for &(u, v) in graph.edges() {
                rows[u].push(v, n, &mut overflow);
                rows[v].push(u, n, &mut overflow);
            }
        }
        Self {
            n,
            rows,
            overflow,
            masks,
            unseen: vec![0; words],
            active: Vec::with_capacity(words),
        }
    }

    fn reset(&mut self) {
        self.unseen.fill(u64::MAX);
        if !self.n.is_multiple_of(64) {
            self.unseen[self.n / 64] = (1 << (self.n % 64)) - 1;
        }
        if !self.rows.is_empty() {
            self.masks.fill(0);
        }
        self.active.clear();
        self.active.extend(0..self.unseen.len());
    }

    fn distances(&mut self, source: usize, dist: &mut [u32], queue: &mut Vec<u32>) {
        self.reset();
        self.unseen[source / 64] &= !(1 << (source % 64));
        dist.fill(u32::MAX);
        dist[source] = 0;
        queue.clear();
        queue.push(source as u32);
        self.traverse(queue, |u, v| dist[v] = dist[u] + 1);
    }

    fn traverse(&mut self, queue: &mut Vec<u32>, mut visit: impl FnMut(usize, usize)) {
        let mut head = 0;
        while head < queue.len() && !self.active.is_empty() {
            let u = queue[head] as usize;
            head += 1;
            let dense = self.rows.is_empty();
            let start = if dense {
                u * self.unseen.len()
            } else {
                let mut row = self.rows[u];
                while let Some(v) = row.next(self.n, &self.overflow) {
                    let v = v as usize - 1;
                    self.masks[v / 64] |= 1 << (v % 64);
                }
                0
            };
            // A retained word contains at least one original neighbor.
            self.active.retain(|&i| {
                let mask = self.masks[start + i];
                if !dense {
                    self.masks[i] = 0;
                }
                let mut found = self.unseen[i] & !mask;
                self.unseen[i] &= mask;
                while found != 0 {
                    let v = i as u32 * 64 + found.trailing_zeros();
                    found &= found - 1;
                    visit(u, v as usize);
                    queue.push(v);
                }
                self.unseen[i] != 0
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::{Xorshift, testutil::simple_graphs};

    fn check(n: usize, edges: Vec<(usize, usize)>) {
        let mut adj = vec![vec![true; n]; n];
        for &(u, v) in &edges {
            adj[u][v] = false;
            adj[v][u] = false;
        }
        let graph = UndirectedEdgeListGraph::from_edges(n, edges);
        let mut component = vec![n; n];
        for (i, group) in graph.complement_connected_components().iter().enumerate() {
            assert!(!group.is_empty());
            for &v in group {
                assert_eq!(component[v as usize], n);
                component[v as usize] = i;
            }
        }
        let mut pairs = vec![vec![1; n]; n];
        graph.for_each_complement_distance(|u, v, d| {
            assert_ne!(u, v);
            assert!(d >= 2);
            assert_eq!(pairs[u][v], 1);
            pairs[u][v] = d;
            pairs[v][u] = d;
        });
        for s in 0..n {
            assert_ne!(component[s], n);
            let mut dist = vec![u32::MAX; n];
            dist[s] = 0;
            let mut queue = vec![s];
            let mut head = 0;
            while head < queue.len() {
                let u = queue[head];
                head += 1;
                let next = dist[u] + 1;
                for (v, d) in dist.iter_mut().enumerate() {
                    if adj[u][v] && *d == u32::MAX {
                        *d = next;
                        queue.push(v);
                    }
                }
            }
            assert_eq!(graph.complement_bfs_distance(s), dist);
            pairs[s][s] = 0;
            assert_eq!(pairs[s], dist);
            for v in 0..n {
                assert_eq!(component[s] == component[v], dist[v] != u32::MAX);
            }
        }
    }

    #[test]
    fn complement_graph() {
        for n in 0..=6 {
            for edges in simple_graphs(n) {
                check(n, edges);
            }
        }
        let mut rng = Xorshift::default();
        for n in [63usize, 64, 65, 127, 128, 129] {
            // Sparse graphs with several vertices of degree at least n / 2.
            for _ in 0..8 {
                let mut p: Vec<_> = (0..n).collect();
                rng.shuffle(&mut p);
                let mut edges = Vec::new();
                let hubs = n.div_ceil(64);
                for i in 0..hubs {
                    for j in i + 1..n {
                        if rng.random(0..if j < hubs { 2 } else { n / 2 }) != 0 {
                            edges.push((p[i], p[j]));
                        }
                    }
                }
                check(n, edges);
            }
            check(
                n,
                (2..n)
                    .flat_map(|v| (0..v - 1).map(move |u| (u, v)))
                    .collect(),
            );
            let mut edges: Vec<_> = (1..n).flat_map(|v| (0..v).map(move |u| (u, v))).collect();
            rng.shuffle(&mut edges);
            for m in [n * n / 4, n * n.div_ceil(64), n * n.div_ceil(64) - 1] {
                check(n, edges[..m].to_vec());
            }
        }
    }
}
