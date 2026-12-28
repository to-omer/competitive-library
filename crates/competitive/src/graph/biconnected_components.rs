use super::{UndirectedEdgeListGraph, low_link_dfs::LowLinkDfs, undirected_dfs::UndirectedDfs};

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

    /// Classes of vertices that no removal of two edges separates, in O(V + E).
    /// Parallel edges and self-loops are allowed.
    pub fn three_edge_connected_components(&self) -> UndirectedComponents {
        let n = self.vertices_size();
        let mut dfs = UndirectedDfs::new(n, self.edges().copied());
        let mut path = Vec::with_capacity(n);
        let mut nodes = Vec::with_capacity(n + 1);
        nodes.push(Chain::default());
        let mut next: Vec<_> = (0..n as u32).collect();
        for root in 1..=n as u32 {
            let mut id = nodes.len() as u32;
            let Ok(mut row) = dfs.visit(root, 0, id) else {
                continue;
            };
            let mut u = root;
            let mut node = Chain::default();
            nodes.push(node);
            loop {
                if let Some(v) = dfs.next(&mut row) {
                    let number = nodes.len() as u32;
                    match dfs.visit(v, u, number) {
                        Ok(child) => {
                            nodes[id as usize] = node;
                            path.push((id, u, row));
                            (id, u, row) = (number, v, child);
                            node = Chain::default();
                            nodes.push(node);
                        }
                        Err(w) if w < id => {
                            node.degree += 1;
                            node.low = node.low.min(w);
                        }
                        Err(w) if w > id => {
                            node.degree -= 1;
                            // The back edge closes the part of the chain containing w.
                            while node.head != 0
                                && node.head <= w
                                && w < nodes[node.head as usize].end
                            {
                                let part = nodes[node.head as usize];
                                node.degree += part.degree;
                                next.swap(u as usize - 1, part.vertex as usize);
                                node.head = part.head;
                            }
                        }
                        _ => {}
                    }
                } else {
                    let Some((parent, p, rest)) = path.pop() else {
                        break;
                    };
                    let mut prev = nodes[parent as usize];
                    if node.head == 0 && node.degree <= 1 {
                        prev.degree += node.degree;
                        prev.low = prev.low.min(node.low);
                    } else {
                        let mut head = if node.degree == 0 {
                            node.head
                        } else {
                            node.end = nodes.len() as u32;
                            node.vertex = u - 1;
                            nodes[id as usize] = node;
                            id
                        };
                        // Keep the chain reaching highest. The other one joins the parent.
                        if nodes[head as usize].low < prev.low {
                            prev.low = nodes[head as usize].low;
                            std::mem::swap(&mut prev.head, &mut head);
                        }
                        while head != 0 {
                            let part = nodes[head as usize];
                            prev.degree += part.degree;
                            next.swap(p as usize - 1, part.vertex as usize);
                            head = part.head;
                        }
                    }
                    (id, u, row, node) = (parent, p, rest, prev);
                }
            }
        }
        let mut vertices = Vec::with_capacity(n);
        let mut starts = Vec::with_capacity(n + 1);
        starts.push(0);
        for start in 0..n as u32 {
            if next[start as usize] == u32::MAX {
                continue;
            }
            let mut v = start;
            loop {
                vertices.push(v);
                v = std::mem::replace(&mut next[v as usize], u32::MAX);
                if v == start {
                    break;
                }
            }
            starts.push(vertices.len() as u32);
        }
        UndirectedComponents { vertices, starts }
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

// Uncontracted chain indexed by DFS preorder. Degree excludes the parent edge
// and the edge to the next node on the chain.
#[derive(Clone, Copy)]
struct Chain {
    degree: i32,
    low: u32,
    head: u32,
    end: u32,
    vertex: u32,
}

impl Default for Chain {
    fn default() -> Self {
        Self {
            degree: 0,
            low: u32::MAX,
            head: 0,
            end: 0,
            vertex: 0,
        }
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

    #[test]
    fn three_edge_components() {
        let mut rng = Xorshift::default();
        for n in 0..=13 {
            let trials = if n == 0 { 1 } else { 1_800 };
            for k in 0..trials {
                let mut edges = Vec::new();
                if n != 0 {
                    for u in 0..n {
                        for _ in 0..k % 5 {
                            edges.push((u, (u + 1).min(n - 1)));
                        }
                    }
                    if k >= 5 {
                        for _ in 0..rng.random(0..=3 * n) {
                            edges.push(rng.random((0..n, 0..n)));
                        }
                    }
                }
                let all = (1 << n) - 1;
                let mut expected = vec![all; n];
                for cut in 1..=(all >> 1) {
                    let mut crossing = edges
                        .iter()
                        .filter(|&&(u, v)| (cut >> u ^ cut >> v) & 1 != 0);
                    if crossing.nth(2).is_none() {
                        for (v, mask) in expected.iter_mut().enumerate() {
                            *mask &= if cut >> v & 1 != 0 { cut } else { all ^ cut };
                        }
                    }
                }
                check(
                    UndirectedEdgeListGraph::from_edges(n, edges).three_edge_connected_components(),
                    expected,
                );
            }
        }
    }
}
