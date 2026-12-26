pub struct UndirectedDfs {
    rows: Vec<Row>,
    overflow: Vec<[u32; 3]>,
}

pub struct Neighbors {
    remaining: [u32; 3],
    parent: u32,
}

impl UndirectedDfs {
    pub fn new(n: usize, edges: impl IntoIterator<Item = (usize, usize)>) -> Self {
        let edges = edges.into_iter();
        let mut rows = vec![Row::default(); n + 1];
        let mut overflow = Vec::with_capacity(edges.size_hint().0);
        for (u, v) in edges {
            for (a, b) in [(u, v), (v, u)] {
                let row = &mut rows[a + 1].neighbors;
                let [x, y, z] = *row;
                *row = if z == 0 {
                    [b as u32 + 1, x, y]
                } else {
                    overflow.push(*row);
                    [b as u32 + 1, (n + overflow.len()) as u32, 0]
                };
            }
        }
        Self { rows, overflow }
    }

    /// Starts a one-based vertex or reports the depth of a previous visit.
    pub fn visit(&mut self, u: u32, parent: u32, depth: u32) -> Result<Neighbors, u32> {
        let row = &mut self.rows[u as usize];
        if row.depth != 0 {
            return Err(row.depth);
        }
        row.depth = depth;
        Ok(Neighbors {
            remaining: row.neighbors,
            parent,
        })
    }

    pub fn next(&self, neighbors: &mut Neighbors) -> Option<u32> {
        loop {
            let [a, b, c] = neighbors.remaining;
            if a == 0 {
                return None;
            }
            neighbors.remaining = if (b as usize) < self.rows.len() {
                [b, c, 0]
            } else {
                self.overflow[b as usize - self.rows.len()]
            };
            if a != neighbors.parent {
                return Some(a);
            }
            // Only the first edge to the parent is a tree edge.
            neighbors.parent = 0;
        }
    }
}

// One-based vertices, zero padding. A link above n replaces the tail of a triple.
#[derive(Clone, Copy, Default)]
struct Row {
    neighbors: [u32; 3],
    depth: u32,
}
