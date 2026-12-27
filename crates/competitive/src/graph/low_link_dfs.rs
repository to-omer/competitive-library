use super::{
    packed_neighbors::NeighborBlocks,
    undirected_dfs::{Adjacency, UndirectedDfs},
};

/// Receives zero-based vertices. Orders and depths start at one.
pub trait LowLinkDfs {
    // Depth suffices for comparing ancestors. LowLink also exposes preorder.
    fn number(order: u32, depth: u32) -> u32;

    /// Returns the initial state of `u`.
    fn enter(&mut self, u: u32, order: u32) -> u32;

    /// `low` is the lowest `number` reached from the subtree of `u`.
    /// `parent` holds the vertex, the depth and the state of the parent.
    fn exit(&mut self, u: u32, low: u32, state: u32, parent: Option<(u32, u32, &mut u32)>);

    fn traverse(&mut self, n: usize, edges: impl IntoIterator<Item = (usize, usize)>) {
        let edges = edges.into_iter();
        let m = edges.size_hint().0;
        if m < 4 * n {
            self.search(n, UndirectedDfs::new(n, edges));
        } else if m >= n.saturating_mul(4 * n.div_ceil(64)) {
            self.search(n, bitmap(n, edges));
        } else {
            self.search(n, blocked(n, edges));
        }
    }

    fn search(&mut self, n: usize, mut graph: UndirectedDfs<impl Adjacency>) {
        let mut path = Vec::with_capacity(n);
        for root in 1..=n as u32 {
            let Ok(mut neighbors) = graph.visit(root, 0, 1) else {
                continue;
            };
            let mut u = root;
            let mut low = 1;
            let mut last = 1;
            let mut state = self.enter(u - 1, last);
            loop {
                if let Some(v) = graph.next(&mut neighbors) {
                    let number = Self::number(last + 1, path.len() as u32 + 2);
                    match graph.visit(v, u, number) {
                        Ok(next) => {
                            path.push((u, neighbors, low, state));
                            last += 1;
                            (u, neighbors, low) = (v, next, number);
                            state = self.enter(u - 1, last);
                        }
                        Err(d) => low = low.min(d),
                    }
                } else if let Some((p, rest, parent_low, mut parent)) = path.pop() {
                    let depth = path.len() as u32 + 1;
                    self.exit(u - 1, low, state, Some((p - 1, depth, &mut parent)));
                    (u, neighbors, low, state) = (p, rest, low.min(parent_low), parent);
                } else {
                    self.exit(u - 1, low, state, None);
                    break;
                }
            }
        }
    }
}

fn blocked(n: usize, edges: impl Iterator<Item = (usize, usize)>) -> UndirectedDfs<NeighborBlocks> {
    let mut rows = vec![(0, 0); n + 1];
    let mut blocks = NeighborBlocks::new(n, 2 * edges.size_hint().0);
    for (u, v) in edges {
        blocks.push(&mut rows[u + 1].0, v as u32 + 1);
        blocks.push(&mut rows[v + 1].0, u as u32 + 1);
    }
    UndirectedDfs {
        rows,
        edges: blocks,
    }
}

impl Adjacency for NeighborBlocks {
    type Cursor = u32;

    fn next(&self, cursor: &mut u32, _: usize) -> Option<u32> {
        self.next(cursor)
    }
}

// Rows of bits for the neighbors and for those joined by parallel edges.
struct Bitmap(Vec<(u64, u64)>);

fn bitmap(n: usize, edges: impl Iterator<Item = (usize, usize)>) -> UndirectedDfs<Bitmap> {
    let words = n.div_ceil(64);
    let mut bitmap = vec![(0u64, 0u64); n * words];
    for (u, v) in edges {
        for (a, b) in [(u, v), (v, u)] {
            let (once, twice) = &mut bitmap[a * words + b / 64];
            let bit = 1u64 << (b % 64);
            *twice |= *once & bit;
            *once |= bit;
        }
    }
    let mut rows = vec![((0, 0, 0), 0); n + 1];
    for (u, row) in rows[1..].iter_mut().enumerate() {
        row.0 = ((u * words) as u32, 0, 0);
    }
    UndirectedDfs {
        rows,
        edges: Bitmap(bitmap),
    }
}

impl Adjacency for Bitmap {
    // The next word, the number of vertices up to it and the bits left before it.
    type Cursor = (u32, u32, u64);

    fn parent_to_skip(&self, &(start, _, _): &Self::Cursor, parent: u32) -> u32 {
        if parent == 0 {
            return 0;
        }
        let v = parent - 1;
        if self.0[(start + v / 64) as usize].1 & (1 << (v % 64)) != 0 {
            0
        } else {
            parent
        }
    }

    fn next(&self, (i, end, bits): &mut Self::Cursor, n: usize) -> Option<u32> {
        while *bits == 0 {
            if *end >= n as u32 {
                return None;
            }
            *bits = self.0[*i as usize].0;
            *i += 1;
            *end += 64;
        }
        let v = bits.trailing_zeros();
        *bits &= *bits - 1;
        Some(*end - 63 + v)
    }
}
