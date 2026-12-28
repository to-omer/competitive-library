use super::{FibHashMap, UndirectedEdgeListGraph};

impl UndirectedEdgeListGraph {
    /// Returns `k` and a proper edge coloring of a simple graph with colors in `0..k`,
    /// in edge order, in expected O(n + m²) time. `k` is at most the maximum degree plus one.
    /// For bipartite graphs, `bipartite_edge_coloring` uses exactly the maximum degree.
    pub fn edge_coloring(&self) -> (usize, Vec<u32>) {
        let n = self.vertices_size();
        let mut degree = vec![0; n];
        for &(u, v) in self.edges() {
            degree[u] += 1;
            degree[v] += 1;
        }
        let count = degree.iter().copied().max().unwrap_or(0) + 1;
        let m = self.edges_size();
        if m <= count {
            return (m, (0..m as u32).collect());
        }
        let mut colors = vec![!0; m];
        if count < n && count.div_ceil(64) > m / count {
            // A few high-degree vertices would require too many full passes.
            self.greedy_sparse(count, &mut colors);
        } else if n - count <= count / 64 {
            // For fixed u, (u + v) mod n is injective in v.
            for (&(u, v), color) in self.edges().zip(&mut colors) {
                let sum = u + v;
                let c = if sum < n { sum } else { sum - n };
                if c < count {
                    *color = c as u32;
                }
            }
        } else {
            let mut free = vec![0; n];
            match self.greedy::<1>(count, &mut colors, &mut free) {
                Ok(used) => return (used, colors),
                Err(left) if count > 64 && left > m / 32 => {
                    // Break up runs of adjacent edges before building the fans.
                    colors.fill(!0);
                    if let Ok(used) = self.greedy::<31>(count, &mut colors, &mut free) {
                        return (used, colors);
                    }
                }
                Err(_) => {}
            }
        }
        let max = colors.iter().copied().max().unwrap();
        if max != !0 {
            return (max as usize + 1, colors);
        }

        let mut at = Incidence::new(degree);
        for (i, (&(u, v), &color)) in self.edges().zip(&colors).enumerate() {
            if color != !0 {
                at.set(u, color as usize, i as u32);
                at.set(v, color as usize, i as u32);
            }
        }
        let mut fan = Vec::new();
        let mut seen = vec![!0; count];
        for (i, &(u, mut v)) in self.edges().enumerate() {
            if colors[i] != !0 {
                continue;
            }
            let mut edge = i as u32;
            fan.clear();
            let d = loop {
                fan.push((v, edge));
                let d = at.missing(v);
                edge = at.get(u, d);
                if edge == !0 {
                    break d;
                }
                if seen[d] == i {
                    // Swapping the alternating path frees d at u and leaves it
                    // free at one of the two fan vertices that requested d.
                    let (mut x, mut a, mut b) = (u, at.missing(u), d);
                    loop {
                        let next = at.get(x, b);
                        at.set(x, b, at.get(x, a));
                        at.set(x, a, next);
                        if next == !0 {
                            break;
                        }
                        colors[next as usize] = a as u32;
                        let (s, t) = self[next as usize];
                        x ^= s ^ t;
                        std::mem::swap(&mut a, &mut b);
                    }
                    break d;
                }
                seen[d] = i;
                let (s, t) = self[edge as usize];
                v = u ^ s ^ t;
            };
            for (j, &(v, edge)) in fan.iter().enumerate() {
                let c = if at.get(v, d) == !0 {
                    d
                } else {
                    let (w, next) = fan[j + 1];
                    let c = colors[next as usize] as usize;
                    at.set(w, c, !0);
                    c
                };
                colors[edge as usize] = c as u32;
                at.set(u, c, edge);
                at.set(v, c, edge);
                if c == d {
                    break;
                }
            }
        }
        (colors.iter().copied().max().unwrap() as usize + 1, colors)
    }

    fn greedy_sparse(&self, count: usize, colors: &mut [u32]) {
        // A vertex uses each residue mod 64 at most once until its next block
        // starts above every color it has seen, including those of higher blocks.
        let mut blocks = vec![(!0u64, 0u32, 0u32); self.vertices_size()];
        for (&(u, v), color) in self.edges().zip(colors) {
            if blocks[u].0 & blocks[v].0 == 0 {
                let w = if blocks[u].0.count_ones() < blocks[v].0.count_ones() {
                    u
                } else {
                    v
                };
                let next = blocks[w].2 + 1;
                blocks[w] = (!0, next, next);
            }
            let block = blocks[u].1.max(blocks[v].1);
            let mask = blocks[u].0 & blocks[v].0;
            let c = 64 * block as usize + mask.trailing_zeros() as usize;
            if c >= count {
                continue;
            }
            *color = c as u32;
            let bit = mask & mask.wrapping_neg();
            for x in [u, v] {
                let (free, first, last) = &mut blocks[x];
                *free ^= bit;
                *last = (*last).max(block);
                if *free == 0 {
                    *first = *last + 1;
                    *free = !0;
                }
            }
        }
    }

    // Returns the number of colors used, or the number of edges still uncolored.
    fn greedy<const STEP: usize>(
        &self,
        count: usize,
        colors: &mut [u32],
        free: &mut [u64],
    ) -> Result<usize, usize> {
        let mut remaining = colors.len();
        for base in (0..count).step_by(64) {
            if remaining <= count - base {
                let mut next = base as u32;
                for color in colors {
                    if *color == !0 {
                        *color = next;
                        next += 1;
                    }
                }
                return Ok(next as usize);
            }
            free.fill(u64::MAX >> 64usize.saturating_sub(count - base));
            let mut used = 0u64;
            for start in 0..STEP {
                let edges = colors.iter_mut().zip(self.edges());
                for (color, &(u, v)) in edges.skip(start).step_by(STEP) {
                    if base != 0 && *color != !0 {
                        continue;
                    }
                    let mask = free[u] & free[v];
                    if mask == 0 {
                        continue;
                    }
                    let bit = mask & mask.wrapping_neg();
                    free[u] ^= bit;
                    free[v] ^= bit;
                    *color = base as u32 + mask.trailing_zeros();
                    used |= bit;
                    remaining -= 1;
                }
            }
            if remaining == 0 {
                return Ok(base + 64 - used.leading_zeros() as usize);
            }
        }
        Err(remaining)
    }
}

// A vertex of degree k always has a missing color among the first k + 1.
// Store only those slots densely to keep the total space linear.
struct Incidence {
    ends: Vec<usize>,
    first: Vec<u32>,
    slots: Vec<u32>,
    extra: FibHashMap<(usize, usize), u32>,
}

impl Incidence {
    fn new(mut degree: Vec<usize>) -> Self {
        let mut len = 0;
        for d in &mut degree {
            len += *d + 1;
            *d = len;
        }
        Self {
            first: vec![0; degree.len()],
            ends: degree,
            slots: vec![!0; len],
            extra: FibHashMap::default(),
        }
    }

    fn range(&self, v: usize) -> std::ops::Range<usize> {
        let start = if v == 0 { 0 } else { self.ends[v - 1] };
        start..self.ends[v]
    }

    fn missing(&mut self, v: usize) -> usize {
        let row = &self.slots[self.range(v)];
        let first = &mut self.first[v];
        while row[*first as usize] != !0 {
            *first += 1;
        }
        *first as usize
    }

    fn get(&self, v: usize, c: usize) -> u32 {
        self.slots[self.range(v)]
            .get(c)
            .copied()
            .unwrap_or_else(|| self.extra.get(&(v, c)).copied().unwrap_or(!0))
    }

    fn set(&mut self, v: usize, c: usize, e: u32) {
        let range = self.range(v);
        if let Some(slot) = self.slots[range].get_mut(c) {
            if e == !0 {
                self.first[v] = self.first[v].min(c as u32);
            }
            *slot = e;
        } else if e == !0 {
            self.extra.remove(&(v, c));
        } else {
            self.extra.insert((v, c), e);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        graph::UndirectedEdgeListGraph,
        tools::{Xorshift, testutil::simple_graphs},
    };

    fn check(n: usize, edges: Vec<(usize, usize)>) {
        let graph = UndirectedEdgeListGraph::from_edges(n, edges);
        let (count, colors) = graph.edge_coloring();
        assert_eq!(colors.len(), graph.edges_size());
        assert_eq!(count, colors.iter().max().map_or(0, |&c| c as usize + 1));
        let mut incident = vec![vec![]; n];
        for (&(u, v), color) in graph.edges().zip(colors) {
            incident[u].push(color);
            incident[v].push(color);
        }
        assert!(count <= 1 + incident.iter().map(Vec::len).max().unwrap_or(0));
        for row in &mut incident {
            row.sort_unstable();
            assert!(row.windows(2).all(|w| w[0] != w[1]));
        }
    }

    #[test]
    fn proper_coloring() {
        for n in 0..=6 {
            for edges in simple_graphs(n) {
                check(n, edges);
            }
        }
        let mut rng = Xorshift::default();
        for n in [7, 13, 31, 63, 64, 65, 127, 128, 129] {
            for k in 0..192 {
                let mut edges = Vec::new();
                for v in 0..n {
                    for u in 0..v {
                        if k < 2 || rng.rand(64) < k % 64 {
                            edges.push(if rng.gen_bool(0.5) { (u, v) } else { (v, u) });
                        }
                    }
                }
                if k != 0 {
                    rng.shuffle(&mut edges);
                }
                check(n, edges);
            }
        }
        for (n, k) in [(257, 3), (192, 96), (300, 100)] {
            let mut edges: Vec<_> = (0..k).flat_map(|u| (k..n).map(move |v| (u, v))).collect();
            check(n, edges.clone());
            rng.shuffle(&mut edges);
            check(n, edges);
        }
        let clique = (0..128).flat_map(|v| (0..v).map(move |u| (u, v)));
        let star = (129..1025).map(|v| (128, v));
        check(1025, clique.chain(star).collect());
    }
}
