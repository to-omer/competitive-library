use super::{DirectedEdgeListGraph, EdgeListGraph, UndirectedEdgeListGraph};

impl DirectedEdgeListGraph {
    /// Returns the vertices and the edge indices of an Eulerian trail.
    /// With no edges the trail visits vertex 0, or is empty if there are no vertices.
    pub fn eulerian_trail(&self) -> Option<(Vec<u32>, Vec<u32>)> {
        find::<false>(self)
    }
}

impl UndirectedEdgeListGraph {
    /// Returns the vertices and the edge indices of an Eulerian trail.
    /// With no edges the trail visits vertex 0, or is empty if there are no vertices.
    pub fn eulerian_trail(&self) -> Option<(Vec<u32>, Vec<u32>)> {
        find::<true>(self)
    }
}

fn find<const UNDIRECTED: bool>(graph: &EdgeListGraph<impl Sized>) -> Option<(Vec<u32>, Vec<u32>)> {
    let n = graph.vertices_size();
    let edges = graph.edges();
    if n <= 1 {
        let m = edges.len();
        return Some((vec![0; n + m], (0..m as u32).collect()));
    }
    let mut rows = vec![Row::default(); n];
    let mut links = Vec::with_capacity(edges.len() << usize::from(UNDIRECTED));
    let mut start = edges.fold(0, |_, &(u, v)| {
        if UNDIRECTED {
            // Read both heads before updating either, so a loop is linked only once.
            links.extend([rows[u].top, rows[v].top]);
            rows[u].top = (v as u32, links.len() as u32 - 1);
            rows[v].top = (u as u32, links.len() as u32);
        } else {
            links.push(rows[u].top);
            rows[u].top = (v as u32, links.len() as u32);
        }
        rows[u].balance += 1;
        rows[v].balance -= 1;
        u as u32
    });

    // In an undirected graph the parity of out - in equals that of the degree.
    let mut excess = 0;
    for (u, row) in rows.iter().enumerate() {
        let d = if UNDIRECTED {
            row.balance & 1
        } else {
            row.balance.max(0)
        };
        if d != 0 {
            excess += d;
            start = u as u32;
        }
    }
    if excess > 1 + i32::from(UNDIRECTED) {
        return None;
    }

    let m = links.len() >> usize::from(UNDIRECTED);
    let mut vertices = vec![0; m + 1];
    let mut ids = vec![0; m];
    let mut used = vec![false; if UNDIRECTED { m } else { 0 }];
    // The stack grows from the front and the finished trail from the back.
    let (mut top, mut end) = (0, m);
    let mut u = start;
    loop {
        let row = &mut rows[u as usize];
        let (v, next) = row.top;
        if next == 0 {
            vertices[end] = u;
            if top == 0 {
                break;
            }
            top -= 1;
            end -= 1;
            u = vertices[top];
            ids[end] = ids[top];
            continue;
        }
        let i = next - 1;
        row.top = links[i as usize];
        let id = i >> usize::from(UNDIRECTED);
        if UNDIRECTED && std::mem::replace(&mut used[id as usize], true) {
            continue;
        }
        ids[top] = id;
        vertices[top] = u;
        top += 1;
        u = v;
    }
    (end == 0).then_some((vertices, ids))
}

#[derive(Debug, Clone, Copy, Default)]
struct Row {
    top: (u32, u32),
    balance: i32,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::{Xorshift, testutil::exhaustive_sequences};

    fn extend(u: usize, edges: &[(usize, usize)], remaining: usize, undirected: bool) -> bool {
        remaining == 0
            || edges.iter().enumerate().any(|(i, &(a, b))| {
                remaining >> i & 1 != 0
                    && (a == u || undirected && b == u)
                    && extend(a ^ b ^ u, edges, remaining ^ (1 << i), undirected)
            })
    }

    fn check(n: usize, edges: &[(usize, usize)], undirected: bool, exists: bool) {
        let answer = if undirected {
            UndirectedEdgeListGraph::from_edges(n, edges.iter().copied()).eulerian_trail()
        } else {
            DirectedEdgeListGraph::from_edges(n, edges.iter().copied()).eulerian_trail()
        };
        assert_eq!(answer.is_some(), exists);
        if let Some((vertices, ids)) = answer {
            assert_eq!(vertices.len(), edges.len() + usize::from(n != 0));
            assert!(!edges.is_empty() || vertices.iter().all(|&u| u == 0));
            assert_eq!(ids.len(), edges.len());
            let mut used = vec![false; edges.len()];
            for (&i, pair) in ids.iter().zip(vertices.windows(2)) {
                assert!(!std::mem::replace(&mut used[i as usize], true));
                let (a, b) = edges[i as usize];
                let step = (pair[0] as usize, pair[1] as usize);
                assert!(step == (a, b) || undirected && step == (b, a));
            }
        }
    }

    #[test]
    fn eulerian_trail() {
        for n in 0usize..=4 {
            for input in exhaustive_sequences(0..n * n, 0..=4) {
                let edges: Vec<_> = input.into_iter().map(|i| (i / n, i % n)).collect();
                for undirected in [false, true] {
                    let exists = edges.is_empty()
                        || (0..n).any(|u| extend(u, &edges, (1 << edges.len()) - 1, undirected));
                    check(n, &edges, undirected, exists);
                }
            }
        }
        let mut rng = Xorshift::default();
        for n in 1usize..=100 {
            for m in [n, 3 * n, 20 * n] {
                let walk: Vec<_> = rng.random_iter(0..n).take(m + 1).collect();
                let mut edges: Vec<_> = walk.windows(2).map(|w| (w[0], w[1])).collect();
                rng.shuffle(&mut edges);
                check(n, &edges, false, true);
                for (u, v) in &mut edges {
                    if rng.gen_bool(0.5) {
                        std::mem::swap(u, v);
                    }
                }
                check(n, &edges, true, true);
            }
        }
    }
}
