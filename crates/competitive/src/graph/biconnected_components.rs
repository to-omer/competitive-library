use super::undirected_dfs::UndirectedDfs;

#[derive(Debug, Clone)]
pub struct UndirectedComponents {
    vertices: Vec<u32>,
    starts: Vec<u32>,
}

impl UndirectedComponents {
    pub fn size(&self) -> usize {
        self.starts.len() - 1
    }

    pub fn components(&self) -> impl DoubleEndedIterator<Item = &[u32]> {
        self.starts
            .windows(2)
            .map(|w| &self.vertices[w[0] as usize..w[1] as usize])
    }
}

/// Vertex sets of the blocks, including each bridge and each isolated vertex.
/// Parallel edges are allowed and self-loops are ignored.
pub fn biconnected_components(
    n: usize,
    edges: impl IntoIterator<Item = (usize, usize)>,
) -> UndirectedComponents {
    decompose::<true>(n, edges)
}

/// Components after deleting all bridges. Parallel edges and self-loops are allowed.
pub fn two_edge_connected_components(
    n: usize,
    edges: impl IntoIterator<Item = (usize, usize)>,
) -> UndirectedComponents {
    decompose::<false>(n, edges)
}

fn decompose<const BLOCKS: bool>(
    n: usize,
    edges: impl IntoIterator<Item = (usize, usize)>,
) -> UndirectedComponents {
    let mut graph = UndirectedDfs::new(n, edges);
    let mut vertices = Vec::with_capacity(if BLOCKS { 2 * n } else { n });
    let mut starts = Vec::with_capacity(n + 1);
    starts.push(0);
    let mut path = Vec::with_capacity(n);
    let mut active = Vec::with_capacity(n);
    for root in 1..=n as u32 {
        let Ok(mut neighbors) = graph.visit(root, 0, 1) else {
            continue;
        };
        let before = starts.len();
        let mut u = root;
        let mut low = 1;
        let mut start = 0;
        active.push(root - 1);
        loop {
            if let Some(v) = graph.next(&mut neighbors) {
                let depth = path.len() as u32 + 2;
                match graph.visit(v, u, depth) {
                    Ok(next) => {
                        path.push((u, neighbors, low, start));
                        (u, neighbors, low, start) = (v, next, depth, active.len());
                        active.push(v - 1);
                    }
                    Err(d) => low = low.min(d),
                }
            } else if let Some((p, rest, parent_low, parent_start)) = path.pop() {
                // Reaching only the parent still closes a block, but does not make a bridge.
                let parent_depth = path.len() as u32 + 1;
                if low > parent_depth || (BLOCKS && low == parent_depth) {
                    vertices.extend_from_slice(&active[start..]);
                    if BLOCKS {
                        vertices.push(p - 1);
                    }
                    starts.push(vertices.len() as u32);
                    active.truncate(start);
                }
                (u, neighbors, low, start) = (p, rest, low.min(parent_low), parent_start);
            } else {
                if !BLOCKS || starts.len() == before {
                    vertices.extend_from_slice(&active);
                    starts.push(vertices.len() as u32);
                }
                active.clear();
                break;
            }
        }
    }
    UndirectedComponents { vertices, starts }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::Xorshift;

    fn graphs() -> impl Iterator<Item = (usize, Vec<(usize, usize)>)> {
        let mut rng = Xorshift::default();
        std::iter::once((0, vec![])).chain((0..45_000).map(move |_| {
            let n = rng.random(1..=16);
            let m = rng.random(0..=3 * n);
            let edges = (0..m).map(|_| rng.random((0..n, 0..n))).collect();
            (n, edges)
        }))
    }

    fn reachable(n: usize, edges: &[(usize, usize)], vertex: usize, edge: usize) -> Vec<usize> {
        let mut reach: Vec<_> = (0..n).map(|i| 1 << i).collect();
        for (i, &(u, v)) in edges.iter().enumerate() {
            if u != vertex && v != vertex && i != edge {
                reach[u] |= 1 << v;
                reach[v] |= 1 << u;
            }
        }
        for k in 0..n {
            for i in 0..n {
                if reach[i] >> k & 1 != 0 {
                    reach[i] |= reach[k];
                }
            }
        }
        reach
    }

    fn check(actual: UndirectedComponents, mut expected: Vec<usize>) {
        expected.sort_unstable();
        expected.dedup();
        assert_eq!(actual.size(), expected.len());
        let mut masks: Vec<_> = actual
            .components()
            .map(|group| {
                let mask = group.iter().fold(0usize, |mask, &v| mask | 1 << v);
                assert_eq!(mask.count_ones() as usize, group.len());
                mask
            })
            .collect();
        masks.sort_unstable();
        assert_eq!(masks, expected);
    }

    #[test]
    fn vertex_blocks() {
        for (n, edges) in graphs() {
            let mut together = reachable(n, &edges, n, !0);
            for v in 0..n {
                let reach = reachable(n, &edges, v, !0);
                for i in 0..n {
                    if i != v {
                        together[i] &= reach[i] | 1 << v;
                    }
                }
            }
            let mut expected = Vec::new();
            for (u, &set) in together.iter().enumerate() {
                if set == 1 << u {
                    expected.push(set);
                }
                // Two distinct vertices belong to at most one common block.
                for (v, &other) in together[..u].iter().enumerate() {
                    if set >> v & 1 != 0 {
                        expected.push(set & other);
                    }
                }
            }
            check(biconnected_components(n, edges), expected);
        }
    }

    #[test]
    fn edge_components() {
        for (n, edges) in graphs() {
            let mut expected = reachable(n, &edges, n, !0);
            for i in 0..edges.len() {
                for (set, reach) in expected.iter_mut().zip(reachable(n, &edges, n, i)) {
                    *set &= reach;
                }
            }
            check(two_edge_connected_components(n, edges), expected);
        }
    }
}
