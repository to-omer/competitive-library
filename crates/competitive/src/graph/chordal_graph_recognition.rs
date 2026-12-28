use super::{UndirectedEdgeListGraph, packed_neighbors::PackedNeighbors};

impl UndirectedEdgeListGraph {
    /// Returns a perfect elimination order of a simple graph, or an induced cycle
    /// of length at least four, without repeating its first vertex. Takes O(n + m) time.
    pub fn perfect_elimination_order(&self) -> Result<Vec<u32>, Vec<u32>> {
        let n = self.vertices_size();
        let mut rows = vec![Row::default(); n];
        let mut overflow = Vec::new();
        for &(u, v) in self.edges() {
            rows[u].neighbors.push(v, n, &mut overflow);
            rows[v].neighbors.push(u, n, &mut overflow);
        }

        // Maximum cardinality search. A newer bucket entry always wins over
        // an older one, so stale entries can be discarded when popped.
        let mut buckets: Vec<Vec<_>> = vec![(0..n as u32).collect()];
        let mut top = 0;
        let mut order = Vec::with_capacity(n);
        while order.len() < n {
            let Some(v) = buckets[top].pop() else {
                top -= 1;
                continue;
            };
            let row = rows[v as usize];
            if row.score < 0 {
                continue;
            }
            if top >= 2 {
                let head = &mut rows[row.last as usize].child;
                rows[v as usize].sibling = std::mem::replace(head, v + 1);
            }
            rows[v as usize].score = !(order.len() as i32);
            order.push(v);
            let mut neighbors = row.neighbors;
            while let Some(u) = neighbors.next(n, &overflow) {
                let other = &mut rows[u as usize - 1];
                if other.score >= 0 {
                    other.last = v;
                    other.score += 1;
                    let k = other.score as usize;
                    if k == buckets.len() {
                        buckets.push(Vec::new());
                    }
                    buckets[k].push(u - 1);
                    top = top.max(k);
                }
            }
        }

        // Group vertices by their last previously chosen neighbor p. Their
        // other earlier neighbors must all be adjacent to p.
        let mut mark = vec![u32::MAX; n];
        for &p in &order {
            let row = rows[p as usize];
            let mut child = row.child;
            if child == 0 {
                continue;
            }
            let mut neighbors = row.neighbors;
            while let Some(u) = neighbors.next(n, &overflow) {
                mark[u as usize - 1] = p;
            }
            while child != 0 {
                let v = rows[child as usize - 1];
                let mut neighbors = v.neighbors;
                while let Some(u) = neighbors.next(n, &overflow) {
                    let i = u as usize - 1;
                    if rows[i].score > row.score && mark[i] != p {
                        return Err(induced_cycle(&rows, &overflow, child - 1, p, u - 1));
                    }
                }
                child = v.sibling;
            }
        }
        order.reverse();
        Ok(order)
    }
}

#[derive(Clone, Copy, Default)]
struct Row {
    neighbors: PackedNeighbors,
    // Negative scores encode the complement of the search index.
    score: i32,
    last: u32,
    child: u32,
    sibling: u32,
}

fn induced_cycle(rows: &[Row], overflow: &[PackedNeighbors], v: u32, p: u32, u: u32) -> Vec<u32> {
    let n = rows.len();
    let mut parent = vec![u32::MAX; n];
    let mut neighbors = rows[v as usize].neighbors;
    while let Some(w) = neighbors.next(n, overflow) {
        parent[w as usize - 1] = v;
    }
    parent[v as usize] = v;
    parent[u as usize] = u32::MAX;

    // The first failed inclusion in search order guarantees a path from p
    // to u avoiding all other neighbors of v. A shortest one has no chord.
    let mut queue = vec![p];
    let mut head = 0;
    while parent[u as usize] == u32::MAX {
        let w = queue[head];
        head += 1;
        let mut neighbors = rows[w as usize].neighbors;
        while let Some(x) = neighbors.next(n, overflow) {
            let prev = &mut parent[x as usize - 1];
            if *prev == u32::MAX {
                *prev = w;
                queue.push(x - 1);
            }
        }
    }
    let mut cycle = vec![v];
    let mut w = u;
    while w != v {
        cycle.push(w);
        w = parent[w as usize];
    }
    cycle
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::{Xorshift, testutil::simple_graphs};

    fn check(n: usize, edges: Vec<(usize, usize)>) {
        let mut adj = vec![vec![false; n]; n];
        for &(u, v) in &edges {
            adj[u][v] = true;
            adj[v][u] = true;
        }
        let graph = UndirectedEdgeListGraph::from_edges(n, edges);
        let result = graph.perfect_elimination_order();
        let mut remaining: Vec<_> = (0..n).collect();
        while let Some(i) = remaining.iter().position(|&v| {
            remaining.iter().all(|&u| {
                !adj[v][u] || remaining.iter().all(|&w| u == w || !adj[v][w] || adj[u][w])
            })
        }) {
            remaining.swap_remove(i);
        }
        assert_eq!(result.is_ok(), remaining.is_empty());
        let vertices = match &result {
            Ok(order) => {
                assert_eq!(order.len(), n);
                order
            }
            Err(cycle) => {
                assert!(cycle.len() >= 4);
                cycle
            }
        };
        let mut seen = vec![false; n];
        for (i, &v) in vertices.iter().enumerate() {
            let v = v as usize;
            assert!(!seen[v]);
            seen[v] = true;
            for (j, &u) in vertices.iter().enumerate().skip(i + 1) {
                let u = u as usize;
                if result.is_err() {
                    assert_eq!(adj[v][u], j == i + 1 || i == 0 && j + 1 == vertices.len());
                } else if adj[v][u] {
                    for &w in &vertices[j + 1..] {
                        assert!(!adj[v][w as usize] || adj[u][w as usize]);
                    }
                }
            }
        }
    }

    #[test]
    fn perfect_elimination_order() {
        for n in 0..=6 {
            for edges in simple_graphs(n) {
                check(n, edges);
            }
        }
        let mut rng = Xorshift::default();
        for n in 7..=64 {
            check(n, (0..n).map(|i| (i, (i + 1) % n)).collect());
            for d in 1..=n {
                let mut edges = Vec::new();
                for v in 0..n {
                    for u in 0..v {
                        if rng.random(0..n) < d {
                            edges.push((u, v));
                        }
                    }
                }
                rng.shuffle(&mut edges);
                check(n, edges);
                // Join each vertex to a part of an earlier clique.
                let mut edges = Vec::new();
                let mut cliques = vec![vec![0]];
                for v in 1..n {
                    let mut clique = cliques[rng.random(0..v)].clone();
                    clique.retain(|_| rng.random(0..n) < d);
                    edges.extend(clique.iter().map(|&u| (u, v)));
                    clique.push(v);
                    cliques.push(clique);
                }
                rng.shuffle(&mut edges);
                if rng.random(0..2) == 0 {
                    edges.pop();
                }
                check(n, edges);
            }
        }
    }
}
