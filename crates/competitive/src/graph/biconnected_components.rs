use super::{UndirectedEdgeListGraph, low_link_dfs::LowLinkDfs};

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

impl UndirectedEdgeListGraph {
    /// Vertex sets of the blocks, including each bridge and each isolated vertex.
    /// Parallel edges are allowed and self-loops are ignored.
    pub fn biconnected_components(&self) -> UndirectedComponents {
        self.decompose::<true>()
    }

    /// Components after deleting all bridges. Parallel edges and self-loops are allowed.
    pub fn two_edge_connected_components(&self) -> UndirectedComponents {
        self.decompose::<false>()
    }

    fn decompose<const BLOCKS: bool>(&self) -> UndirectedComponents {
        let n = self.vertices_size();
        let mut starts = Vec::with_capacity(n + 1);
        starts.push(0);
        let mut dfs = Decomposition::<BLOCKS> {
            vertices: Vec::with_capacity(if BLOCKS { 2 * n } else { n }),
            starts,
            active: Vec::with_capacity(n),
        };
        dfs.traverse(n, self.edges().copied());
        UndirectedComponents {
            vertices: dfs.vertices,
            starts: dfs.starts,
        }
    }
}

struct Decomposition<const BLOCKS: bool> {
    vertices: Vec<u32>,
    starts: Vec<u32>,
    active: Vec<u32>,
}

impl<const BLOCKS: bool> LowLinkDfs for Decomposition<BLOCKS> {
    fn number(_: u32, depth: u32) -> u32 {
        depth
    }

    fn enter(&mut self, u: u32, _: u32) -> u32 {
        let start = self.active.len() as u32;
        self.active.push(u);
        start
    }

    fn exit(&mut self, u: u32, low: u32, start: u32, parent: Option<(u32, u32, &mut u32)>) {
        match parent {
            // Reaching only the parent still closes a block, but does not make a bridge.
            Some((_, depth, _)) if low < depth || (!BLOCKS && low == depth) => return,
            // A non-isolated root already ends its last child's block.
            None if BLOCKS && self.vertices.last() == Some(&u) => {
                self.active.clear();
                return;
            }
            _ => {}
        }
        let start = start as usize;
        let component = &self.active[start..];
        if component.len() == 1 {
            self.vertices.push(u);
        } else {
            self.vertices.extend_from_slice(component);
        }
        if BLOCKS && let Some((p, _, _)) = parent {
            self.vertices.push(p);
        }
        self.starts.push(self.vertices.len() as u32);
        self.active.truncate(start);
    }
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
            check(
                UndirectedEdgeListGraph::from_edges(n, edges).biconnected_components(),
                expected,
            );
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
            check(
                UndirectedEdgeListGraph::from_edges(n, edges).two_edge_connected_components(),
                expected,
            );
        }
    }
}
