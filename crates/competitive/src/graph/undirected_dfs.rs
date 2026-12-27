use super::{advise_huge_pages, packed_neighbors::PackedNeighbors};

pub struct UndirectedDfs<A = Vec<PackedNeighbors>>
where
    A: Adjacency,
{
    /// The neighbors and the visit number of each one-based vertex.
    pub rows: Vec<(A::Cursor, u32)>,
    pub edges: A,
}

pub struct Neighbors<C> {
    remaining: C,
    parent: u32,
}

pub trait Adjacency {
    type Cursor: Copy;

    fn parent_to_skip(&self, _: &Self::Cursor, parent: u32) -> u32 {
        parent
    }

    fn next(&self, cursor: &mut Self::Cursor, n: usize) -> Option<u32>;
}

impl UndirectedDfs {
    pub fn new(n: usize, edges: impl IntoIterator<Item = (usize, usize)>) -> Self {
        let edges = edges.into_iter();
        let mut rows = Vec::with_capacity(n + 1);
        let mut overflow = Vec::with_capacity(edges.size_hint().0);
        advise_huge_pages(&mut overflow);
        advise_huge_pages(&mut rows);
        rows.resize(n + 1, (PackedNeighbors::default(), 0));
        for (u, v) in edges {
            rows[u + 1].0.push(v, n, &mut overflow);
            rows[v + 1].0.push(u, n, &mut overflow);
        }
        Self {
            rows,
            edges: overflow,
        }
    }
}

impl<A> UndirectedDfs<A>
where
    A: Adjacency,
{
    /// Starts a one-based vertex or reports the nonzero number of a previous visit.
    pub fn visit(&mut self, u: u32, parent: u32, number: u32) -> Result<Neighbors<A::Cursor>, u32> {
        let (remaining, old) = &mut self.rows[u as usize];
        if *old != 0 {
            return Err(*old);
        }
        *old = number;
        Ok(Neighbors {
            remaining: *remaining,
            parent: self.edges.parent_to_skip(remaining, parent),
        })
    }

    pub fn next(&self, neighbors: &mut Neighbors<A::Cursor>) -> Option<u32> {
        loop {
            let a = self
                .edges
                .next(&mut neighbors.remaining, self.rows.len() - 1)?;
            if a != neighbors.parent {
                return Some(a);
            }
            // Only the first edge to the parent is a tree edge.
            neighbors.parent = 0;
        }
    }
}

impl Adjacency for Vec<PackedNeighbors> {
    type Cursor = PackedNeighbors;

    fn next(&self, cursor: &mut PackedNeighbors, n: usize) -> Option<u32> {
        cursor.next(n, self)
    }
}
