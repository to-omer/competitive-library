use super::low_link_dfs::LowLinkDfs;

#[derive(Debug, Clone)]
pub struct LowLink {
    pub low: Vec<u32>,
    pub ord: Vec<u32>,
    pub articulation: Vec<u32>,
    pub bridge: Vec<(u32, u32)>,
}

impl LowLink {
    /// Finds articulation points and bridges. `ord` restarts at zero in each component.
    pub fn from_edges(n: usize, edges: impl IntoIterator<Item = (usize, usize)>) -> Self {
        let mut result = Self {
            low: vec![0; n],
            ord: vec![0; n],
            articulation: Vec::with_capacity(n.saturating_sub(2)),
            bridge: Vec::with_capacity(n.saturating_sub(1)),
        };
        result.traverse(n, edges);
        result
    }
}

impl LowLinkDfs for LowLink {
    fn number(order: u32, _: u32) -> u32 {
        order
    }

    fn enter(&mut self, u: u32, order: u32) -> u32 {
        self.ord[u as usize] = order - 1;
        0
    }

    fn exit(&mut self, u: u32, low: u32, cuts: u32, parent: Option<(u32, u32, &mut u32)>) {
        self.low[u as usize] = low - 1;
        if cuts > u32::from(parent.is_none()) {
            self.articulation.push(u);
        }
        if let Some((p, _, count)) = parent {
            let order = self.ord[p as usize] + 1;
            *count += u32::from(low >= order);
            if low > order {
                self.bridge.push((p.min(u), p.max(u)));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{rand, tools::Xorshift};

    fn components(
        adjacency: &[Vec<(usize, usize)>],
        removed_vertex: usize,
        removed_eid: usize,
    ) -> usize {
        let mut visited = vec![false; adjacency.len()];
        if removed_vertex < adjacency.len() {
            visited[removed_vertex] = true;
        }
        let mut count = 0;
        for root in 0..adjacency.len() {
            if visited[root] {
                continue;
            }
            count += 1;
            visited[root] = true;
            let mut stack = vec![root];
            while let Some(u) = stack.pop() {
                for &(v, eid) in &adjacency[u] {
                    if eid != removed_eid && !visited[v] {
                        visited[v] = true;
                        stack.push(v);
                    }
                }
            }
        }
        count
    }

    // Follows the reported preorder and returns the lowest number reached from `u`.
    fn replay(
        u: usize,
        parent_eid: usize,
        now: &mut u32,
        adjacency: &[Vec<(usize, usize)>],
        actual: &LowLink,
    ) -> u32 {
        assert_eq!(actual.ord[u], *now);
        *now += 1;
        let mut low = actual.ord[u];
        let mut neighbors = adjacency[u].clone();
        neighbors.sort_unstable_by_key(|&(v, _)| actual.ord[v]);
        for (v, eid) in neighbors {
            if eid != parent_eid {
                low = low.min(if actual.ord[v] < *now {
                    actual.ord[v]
                } else {
                    replay(v, eid, now, adjacency, actual)
                });
            }
        }
        assert_eq!(actual.low[u], low);
        low
    }

    #[test]
    fn test_low_link() {
        let mut rng = Xorshift::default();
        for i in 0..30_000 {
            let n: usize = if i % 1200 == 0 {
                64
            } else {
                rng.random(if i % 300 == 0 { 65..=80 } else { 0..=8 })
            };
            // The representation changes at 4n and, from 65 vertices on, 8n edges.
            rand!(
                rng, band: 0..3usize, m: 4 * band * n..=4 * (band + 1) * n, k: 1..=n.max(1),
                free: 0..=k, exact: m / 2..=m, mut edges: [(0..n, 0..n); m],
            );
            // Except for `free` edges, connect vertices congruent modulo `k`.
            for (u, v) in edges.iter_mut().skip(free) {
                *v = *v - *v % k + *u % k;
                if *v >= n {
                    *v -= k;
                }
            }
            let mut adjacency = vec![vec![]; n];
            for (eid, &(u, v)) in edges.iter().enumerate() {
                adjacency[u].push((v, eid));
                adjacency[v].push((u, eid));
            }
            let component_count = components(&adjacency, !0, !0);
            let expected_articulation: Vec<_> = (0..n)
                .filter(|&vertex| components(&adjacency, vertex, !0) > component_count)
                .map(|v| v as u32)
                .collect();
            let mut expected_bridges: Vec<_> = edges
                .iter()
                .enumerate()
                .filter(|&(eid, _)| components(&adjacency, !0, eid) > component_count)
                .map(|(_, &(u, v))| (u.min(v) as u32, u.max(v) as u32))
                .collect();
            expected_bridges.sort_unstable();

            // The size hint covers only the first `exact` edges.
            let (exact, rest) = edges.split_at(exact);
            let edges = exact.iter().chain(rest.iter().filter(|_| true)).copied();
            let mut low_link = LowLink::from_edges(n, edges);
            low_link.articulation.sort_unstable();
            low_link.bridge.sort_unstable();

            assert_eq!(low_link.articulation, expected_articulation);
            assert_eq!(low_link.bridge, expected_bridges);

            let mut visited = 0;
            for u in (0..n).filter(|&u| low_link.ord[u] == 0) {
                let mut now = 0;
                replay(u, !0, &mut now, &adjacency, &low_link);
                visited += now as usize;
            }
            assert_eq!(visited, n);
        }
    }
}
