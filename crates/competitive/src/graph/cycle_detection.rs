use super::DirectedEdgeListGraph;

impl DirectedEdgeListGraph {
    /// Returns the edge indices of a simple directed cycle in traversal order.
    pub fn cycle_detection(&self) -> Option<Vec<u32>> {
        let n = self.vertices_size();
        let m = self.edges_size();
        if m >= 2 * n {
            return peel_sinks(self);
        }

        let words = n.div_ceil(64);
        let mut incoming = vec![0u64; words];
        for &(_, v) in self.edges() {
            incoming[v / 64] |= 1 << (v % 64);
        }
        let covered: usize = incoming.iter().map(|x| x.count_ones() as usize).sum();
        // Estimate the number of vertices with both kinds of edge by covered²/n.
        if 5 * (covered as u128).pow(2) >= 2 * m as u128 * n as u128 {
            return search(n, self.edges().map(|&(u, v)| (u as u32, v as u32)));
        }
        let mut outgoing = vec![0u64; words];
        for &(u, _) in self.edges() {
            outgoing[u / 64] |= 1 << (u % 64);
        }
        // Drop the edges out of sources and into sinks without branching.
        let mut arcs = Vec::with_capacity(m);
        for (id, &(u, v)) in self.edges().enumerate() {
            let keep = (incoming[u / 64] >> (u % 64)) & (outgoing[v / 64] >> (v % 64)) & 1;
            arcs.push((u as u32, v as u32, id as u32));
            arcs.truncate(arcs.len() - 1 + keep as usize);
        }
        let mut ids = search(n, arcs.iter().map(|&(u, v, _)| (u, v)))?;
        for id in &mut ids {
            *id = arcs[*id as usize].2;
        }
        Some(ids)
    }
}

// Reverse DFS. A sentinel in the edge slot marks a vertex on the current path.
fn search(n: usize, edges: impl ExactSizeIterator<Item = (u32, u32)>) -> Option<Vec<u32>> {
    let mut top = vec![(0u32, 0u32); n];
    let mut root = 0;
    let mut rest = vec![(0, 0); edges.len()];
    for (i, (u, v)) in edges.enumerate() {
        let v = v as usize;
        let row = std::mem::replace(&mut top[v], (u, i as u32 + 1));
        if row.1 != 0 {
            root = v;
        }
        rest[i] = row;
    }
    let mut path: Vec<(u32, u32)> = Vec::with_capacity(n);
    for start in std::iter::once(root).chain(0..n) {
        if top[start].1 == 0 {
            continue;
        }
        let mut u = start;
        loop {
            let (v, id) = top[u];
            if id == !0 {
                let cycle = &path[v as usize..];
                return Some(cycle.iter().rev().map(|&(_, i)| i - 1).collect());
            }
            if id == 0 {
                let Some((p, i)) = path.pop() else { break };
                u = p as usize;
                top[u] = rest[i as usize - 1];
            } else {
                top[u] = (path.len() as u32, !0);
                path.push((u as u32, id));
                u = v as usize;
            }
        }
    }
    None
}

fn peel_sinks(graph: &DirectedEdgeListGraph) -> Option<Vec<u32>> {
    let n = graph.vertices_size();
    let mut offset = vec![0u32; n + 1];
    let mut degree = vec![0u32; n];
    for &(u, v) in graph.edges() {
        offset[v] += 1;
        degree[u] += 1;
    }
    let mut sum = 0;
    for x in &mut offset {
        sum += *x;
        *x = sum;
    }
    let mut from = vec![0; sum as usize];
    for &(u, v) in graph.edges() {
        offset[v] -= 1;
        from[offset[v] as usize] = u as u32;
    }
    let mut queue = vec![0; n];
    let mut tail = 0;
    for (i, &d) in degree.iter().enumerate() {
        queue[tail] = i as u32;
        tail += usize::from(d == 0);
    }
    let mut head = 0;
    while head < tail && tail < n {
        let u = queue[head] as usize;
        head += 1;
        for &v in &from[offset[u] as usize..offset[u + 1] as usize] {
            degree[v as usize] -= 1;
            if degree[v as usize] == 0 {
                queue[tail] = v;
                tail += 1;
            }
        }
    }
    if tail == n {
        return None;
    }

    // Each surviving vertex has a surviving successor, so any choices reach a cycle.
    let mut next = vec![(0u32, 0u32); n];
    let mut u = 0;
    for (id, &(a, b)) in graph.edges().enumerate() {
        if degree[b] != 0 {
            next[a] = (b as u32, id as u32);
            u = a;
        }
    }
    queue.clear();
    while degree[u] != 0 {
        degree[u] = 0;
        let (v, id) = next[u];
        next[u].0 = queue.len() as u32;
        queue.push(id);
        u = v as usize;
    }
    Some(queue.split_off(next[u].0 as usize))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::{Xorshift, testutil::exhaustive_sequences};

    fn check(n: usize, edges: &[(usize, usize)]) {
        let mut reach = vec![0u128; n];
        for &(u, v) in edges {
            reach[u] |= 1 << v;
        }
        for i in 0..n {
            for j in 0..n {
                if reach[j] >> i & 1 != 0 {
                    reach[j] |= reach[i];
                }
            }
        }
        let cyclic = (0..n).any(|i| reach[i] >> i & 1 != 0);
        let ans = DirectedEdgeListGraph::from_edges(n, edges.iter().copied()).cycle_detection();
        assert_eq!(ans.is_some(), cyclic);
        if let Some(ids) = ans {
            let first = edges[ids[0] as usize].0;
            let mut pos = first;
            let mut seen = vec![false; n];
            for id in ids {
                let (u, v) = edges[id as usize];
                assert_eq!(pos, u);
                assert!(!std::mem::replace(&mut seen[u], true));
                pos = v;
            }
            assert_eq!(pos, first);
        }
    }

    #[test]
    fn directed_cycle() {
        for n in 0usize..=4 {
            for adjacency in exhaustive_sequences([false, true], n * n..=n * n) {
                let edges: Vec<_> = (0..n * n)
                    .filter(|&i| adjacency[i])
                    .map(|i| (i / n, i % n))
                    .collect();
                check(n, &edges);
            }
        }
        let mut rng = Xorshift::default();
        for n in (2usize..=64).chain([65, 127, 128]) {
            let mut order: Vec<_> = (0..n).collect();
            for m in [n - 1, n, 2 * n - 1, 2 * n, 8 * n, 32 * n] {
                for _ in 0..5 {
                    rng.shuffle(&mut order);
                    let len = rng.random(1..=n);
                    let mut edges: Vec<_> = order[..len].windows(2).map(|p| (p[0], p[1])).collect();
                    for _ in len - 1..m {
                        let a = rng.random(0..n - 1);
                        let b = rng.random(a + 1..n);
                        edges.push((order[a], order[b]));
                    }
                    rng.shuffle(&mut edges);
                    check(n, &edges);
                    edges.push((order[len - 1], order[0]));
                    rng.shuffle(&mut edges);
                    check(n, &edges);
                }
            }
        }
    }
}
