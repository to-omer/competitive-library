use super::UndirectedEdgeListGraph;

impl UndirectedEdgeListGraph {
    /// Returns the vertices and the edge indices of a simple cycle in traversal order.
    /// The first vertex is not repeated at the end. A self-loop or two parallel edges form a cycle.
    pub fn cycle_detection(&self) -> Option<(Vec<u32>, Vec<u32>)> {
        let n = self.vertices_size();
        let mut rows = vec![Row::default(); n];
        for (i, &(u, v)) in self.edges().enumerate() {
            if u == v {
                return Some((vec![u as u32], vec![i as u32]));
            }
            for (a, b) in [(u, v), (v, u)] {
                let row = &mut rows[a];
                row.degree += 1;
                row.to ^= b as u32;
                row.id ^= i as u32;
            }
        }

        // XOR recovers the only remaining edge at a leaf, or the other edge
        // at a degree-two vertex given the one we arrived on.
        for root in 0..n {
            if rows[root].degree != 1 {
                continue;
            }
            let Row { mut to, mut id, .. } = rows[root];
            rows[root].degree = 0;
            let mut u = root as u32;
            loop {
                let row = &mut rows[to as usize];
                if row.degree != 2 {
                    row.degree -= 1;
                    row.to ^= u;
                    row.id ^= id;
                    break;
                }
                row.degree = 0;
                id ^= row.id;
                (u, to) = (to, u ^ row.to);
            }
        }

        let endpoints = self.edges().map(|&(u, v)| (u as u32, v as u32));
        let start = rows.iter().position(|r| r.degree != 0)?;
        let mut vertices = Vec::with_capacity(n);
        let mut ids = Vec::with_capacity(n);
        if rows.iter().all(|r| r.degree <= 2) {
            let (i, (s, mut u)) = endpoints
                .enumerate()
                .find(|&(_, (a, b))| rows[a as usize].degree != 0 && rows[b as usize].degree != 0)
                .unwrap();
            let mut id = i as u32;
            let mut prev = s;
            vertices.push(s);
            ids.push(id);
            while u != s {
                let row = rows[u as usize];
                vertices.push(u);
                id ^= row.id;
                ids.push(id);
                (prev, u) = (u, prev ^ row.to);
            }
            return Some((vertices, ids));
        }

        // Two incident edges per surviving vertex suffice for a walk that
        // never uses the same edge twice in succession.
        let mut second = vec![(0, 0); n];
        for (i, (u, v)) in endpoints.enumerate() {
            if rows[u as usize].degree != 0 && rows[v as usize].degree != 0 {
                for (a, b) in [(u, v), (v, u)] {
                    let row = &mut rows[a as usize];
                    second[a as usize] = (row.to, row.id);
                    row.to = b;
                    row.id = i as u32;
                }
            }
        }
        let mut u = start as u32;
        let mut prev = !0;
        while rows[u as usize].degree != 0 {
            let row = &mut rows[u as usize];
            let (v, id) = if prev == row.id {
                second[u as usize]
            } else {
                (row.to, row.id)
            };
            row.degree = 0;
            vertices.push(u);
            ids.push(id);
            u = v;
            prev = id;
        }
        let l = vertices.iter().position(|&w| u == w).unwrap();
        vertices.drain(..l);
        ids.drain(..l);
        Some((vertices, ids))
    }
}

#[derive(Clone, Copy, Default)]
struct Row {
    degree: u32,
    to: u32,
    id: u32,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::{Xorshift, testutil::exhaustive_sequences};

    fn check(n: usize, edges: &[(usize, usize)]) {
        let mut component: Vec<_> = (0..n).collect();
        let mut forest = true;
        for &(u, v) in edges {
            let (a, b) = (component[u], component[v]);
            if a == b {
                forest = false;
                break;
            }
            for id in &mut component {
                if *id == a {
                    *id = b;
                }
            }
        }
        let answer =
            UndirectedEdgeListGraph::from_edges(n, edges.iter().copied()).cycle_detection();
        assert_eq!(answer.is_none(), forest);
        if let Some((mut vertices, ids)) = answer {
            assert_eq!(ids.len(), vertices.len());
            assert!(!vertices.is_empty());
            let mut used = vec![false; edges.len()];
            let mut seen = vec![false; n];
            vertices.push(vertices[0]);
            for (&id, pair) in ids.iter().zip(vertices.windows(2)) {
                assert!(!std::mem::replace(&mut used[id as usize], true));
                let (u, v) = (pair[0] as usize, pair[1] as usize);
                assert!(!std::mem::replace(&mut seen[u], true));
                let edge = edges[id as usize];
                assert!(edge == (u, v) || edge == (v, u));
            }
        }
    }

    #[test]
    fn undirected_cycle() {
        for n in 0usize..=4 {
            for input in exhaustive_sequences(0..n * n, 0..=4) {
                let edges: Vec<_> = input.into_iter().map(|i| (i / n, i % n)).collect();
                check(n, &edges);
            }
        }
        let mut rng = Xorshift::default();
        for n in 1usize..=100 {
            let mut order: Vec<_> = (0..n).collect();
            for _ in 0..40 {
                rng.shuffle(&mut order);
                let mut edges: Vec<_> = (1..n)
                    .map(|i| (order[i], order[rng.random(0..i)]))
                    .collect();
                for m in [n - 1, n, n + 1, 3 * n] {
                    while edges.len() < m {
                        edges.push(rng.random((0..n, 0..n)));
                    }
                    rng.shuffle(&mut edges);
                    check(n, &edges);
                }
            }
        }
    }
}
