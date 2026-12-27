use super::{UndirectedEdgeListGraph, undirected_dfs::UndirectedDfs};

impl UndirectedEdgeListGraph {
    /// Returns the vertices of each cycle in traversal order, or `None` if two cycles share an edge.
    /// A self-loop is a cycle of one vertex, and two parallel edges form a cycle of two vertices.
    pub fn cactus_cycles(&self) -> Option<Vec<Vec<u32>>> {
        let n = self.vertices_size();
        let mut cycles = Vec::new();
        // At most one non-tree edge can be charged to each forest edge.
        let limit = 2 * n.saturating_sub(1);
        let mut edges = self.edges().copied().filter(|&(u, v)| {
            if u == v {
                cycles.push(vec![u as u32]);
            }
            u != v
        });
        let mut graph = UndirectedDfs::new(n, edges.by_ref().take(limit));
        if edges.next().is_some() {
            return None;
        }
        let mut path = Vec::new();
        for root in 1..=n as u32 {
            let Ok(first) = graph.visit(root, 0, 1) else {
                continue;
            };
            path.push((root, first, false));
            while let Some((u, neighbors, _)) = path.last_mut() {
                let Some(v) = graph.next(neighbors) else {
                    path.pop();
                    continue;
                };
                let parent = *u;
                let depth = path.len() as u32;
                match graph.visit(v, parent, depth + 1) {
                    Ok(next) => path.push((v, next, false)),
                    Err(d) if d < depth => {
                        // A back edge claims exactly the tree edges below its ancestor.
                        for (_, _, used) in &mut path[d as usize..] {
                            if *used {
                                return None;
                            }
                            *used = true;
                        }
                        cycles.push(
                            path[d as usize - 1..]
                                .iter()
                                .map(|&(x, _, _)| x - 1)
                                .collect(),
                        );
                    }
                    _ => {}
                }
            }
        }
        Some(cycles)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::{
        Xorshift,
        testutil::{exhaustive_sequences, simple_graphs},
    };

    fn canonical(mut cycle: Vec<u32>) -> Vec<u32> {
        let start = cycle.iter().enumerate().min_by_key(|&(_, x)| x).unwrap().0;
        cycle.rotate_left(start);
        if cycle[1..].first() > cycle.last() {
            cycle[1..].reverse();
        }
        cycle
    }

    fn check(n: usize, edges: &[(usize, usize)]) {
        // Count simple paths between the endpoints after deleting each edge.
        let mut expected = Vec::new();
        let mut valid = true;
        for (i, &(s, t)) in edges.iter().enumerate() {
            let mut paths = vec![vec![s as u32]];
            let mut found = false;
            while let Some(path) = paths.pop() {
                let u = *path.last().unwrap() as usize;
                if u == t {
                    if found {
                        valid = false;
                        break;
                    }
                    found = true;
                    expected.push(canonical(path));
                    continue;
                }
                for (j, &(a, b)) in edges.iter().enumerate() {
                    if j == i || a != u && b != u {
                        continue;
                    }
                    let v = (a ^ b ^ u) as u32;
                    if !path.contains(&v) {
                        let mut next = path.clone();
                        next.push(v);
                        paths.push(next);
                    }
                }
            }
            if !valid {
                break;
            }
        }
        let actual = UndirectedEdgeListGraph::from_edges(n, edges.iter().copied()).cactus_cycles();
        assert_eq!(actual.is_some(), valid);
        if let Some(cycles) = actual {
            let mut got: Vec<_> = cycles
                .into_iter()
                .flat_map(|cycle| {
                    let len = cycle.len();
                    std::iter::repeat_n(canonical(cycle), len)
                })
                .collect();
            got.sort_unstable();
            expected.sort_unstable();
            assert_eq!(got, expected);
        }
    }

    #[test]
    fn cactus() {
        for n in 0usize..=3 {
            let pairs: Vec<_> = (0..n).flat_map(|u| (u..n).map(move |v| (u, v))).collect();
            for counts in exhaustive_sequences(0..4, pairs.len()..=pairs.len()) {
                let edges: Vec<_> = pairs
                    .iter()
                    .zip(counts)
                    .flat_map(|(&e, c)| std::iter::repeat_n(e, c))
                    .collect();
                check(n, &edges);
            }
        }
        for n in 4..=6 {
            for edges in simple_graphs(n) {
                check(n, &edges);
            }
        }
        let mut rng = Xorshift::default();
        for n in 2usize..=18 {
            for _ in 0..30 {
                let mut edges = Vec::new();
                let mut i = 1;
                while i < n {
                    let mut j = rng.random(0..i);
                    let start = j;
                    let end = rng.random(i + 1..=n);
                    for v in i..end {
                        edges.push((j, v));
                        j = v;
                    }
                    if rng.gen_bool(0.5) {
                        edges.push((j, start));
                    }
                    i = end;
                }
                rng.shuffle(&mut edges);
                check(n, &edges);
                edges.push(rng.random((0..n, 0..n)));
                check(n, &edges);
            }
        }
    }
}
