use super::{DecimalField, MarkedScan, Scan, ScanSource};
use std::{marker::PhantomData, ops::Range, slice::Iter};

#[derive(Clone, Debug)]
/// Graph represented by a list of edges.
pub struct EdgeListGraph {
    vsize: usize,
    edges: Vec<(usize, usize)>,
}
impl EdgeListGraph {
    /// Construct empty graph.
    pub fn new(vsize: usize) -> Self {
        Self {
            vsize,
            edges: Vec::new(),
        }
    }
    /// Return the number of vertices.
    pub fn vertices_size(&self) -> usize {
        self.vsize
    }
    /// Return the number of edges.
    pub fn edges_size(&self) -> usize {
        self.edges.len()
    }
    /// Return an iterator over graph vertices.
    pub fn vertices(&self) -> Range<usize> {
        0..self.vertices_size()
    }
    pub fn edges(&self) -> Iter<'_, (usize, usize)> {
        self.edges.iter()
    }
    /// Construct graph from edges.
    pub fn from_edges(vsize: usize, edges: Vec<(usize, usize)>) -> Self {
        Self { vsize, edges }
    }

    pub fn into_edges(self) -> Vec<(usize, usize)> {
        self.edges
    }
}
impl std::ops::Index<usize> for EdgeListGraph {
    type Output = (usize, usize);
    fn index(&self, index: usize) -> &Self::Output {
        &self.edges[index]
    }
}

pub struct EdgeListGraphScanner<U: Scan<Output = usize>, T: Scan> {
    vsize: usize,
    esize: usize,
    _marker: PhantomData<fn() -> (U, T)>,
}

impl<U: Scan<Output = usize>, T: Scan> EdgeListGraphScanner<U, T> {
    pub fn new(vsize: usize, esize: usize) -> Self {
        Self {
            vsize,
            esize,
            _marker: PhantomData,
        }
    }
}

impl<U: Scan<Output = usize>, T: Scan> MarkedScan for EdgeListGraphScanner<U, T> {
    type Output = (EdgeListGraph, Vec<<T as Scan>::Output>);
    fn mscan<I: ScanSource>(self, iter: &mut I) -> Option<Self::Output> {
        let mut rest = Vec::with_capacity(self.esize);
        if let Some(field) = U::LAYOUT.field()
            && T::LAYOUT.u32_token_bounds() == Some((0, 0))
            && let Some(edges) =
                iter.try_read_decimal_rows(self.esize, self.esize, field, |[u, v]| {
                    (U::from_decimal(u), U::from_decimal(v))
                })
        {
            for _ in 0..self.esize {
                rest.push(T::scan(iter)?);
            }
            return Some((EdgeListGraph::from_edges(self.vsize, edges), rest));
        }
        let mut edges = Vec::with_capacity(self.esize);
        if let Some(field) = DecimalField::common(&[U::LAYOUT.field(), T::LAYOUT.field()])
            && iter
                .try_read_decimal_rows(self.esize, self.esize, field, |[u, v, weight]| {
                    edges.push((U::from_decimal(u), U::from_decimal(v)));
                    rest.push(T::from_decimal(weight));
                })
                .is_some()
        {
            return Some((EdgeListGraph::from_edges(self.vsize, edges), rest));
        }
        for _ in 0..self.esize {
            edges.push((U::scan(iter)?, U::scan(iter)?));
            rest.push(T::scan(iter)?);
        }
        let graph = EdgeListGraph::from_edges(self.vsize, edges);
        Some((graph, rest))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::{BoundedInt, FastInput, Scanner};
    use std::fmt::Write as _;

    type UsizeU32 = BoundedInt<usize, { u32::MAX as u128 }>;

    #[test]
    fn test_edge_list_graph_scanner() {
        let mut input = String::new();
        let records = 6000;
        for i in 0..records {
            writeln!(input, "{} {} {}", i % 3, i % 7, u32::MAX - i).unwrap();
        }
        input.push_str("42                 ");
        let marker = || EdgeListGraphScanner::<UsizeU32, u32>::new(7, records as usize);
        let mut scalar = Scanner::new(&input);
        let (scalar_graph, scalar_weights) = marker().mscan(&mut scalar).unwrap();
        let mut fast = unsafe { FastInput::from_slice(input.as_bytes()) };
        let (graph, weights) = marker().mscan(&mut fast).unwrap();
        assert_eq!(graph.vertices_size(), 7);
        assert_eq!(graph.edges().len(), records as usize);
        assert_eq!(weights.len(), records as usize);
        assert!(graph.edges().eq(scalar_graph.edges()));
        assert_eq!(weights, scalar_weights);
        for (i, (&(u, v), weight)) in graph.edges().zip(weights).enumerate() {
            assert_eq!((u, v, weight), (i % 3, i % 7, u32::MAX - i as u32));
        }
        assert_eq!(scalar.read_u32(), Some(42));
        assert_eq!(fast.read_u32(), Some(42));

        let mut u_in = String::new();
        for i in 0..records {
            writeln!(u_in, "{} {}", i % 5, i % 7).unwrap();
        }
        u_in.push_str("99                 ");
        let mut u_fast = unsafe { FastInput::from_slice(u_in.as_bytes()) };
        let (ug, uw) = EdgeListGraphScanner::<usize, ()>::new(7, records as usize)
            .mscan(&mut u_fast)
            .unwrap();
        assert_eq!(uw.len(), records as usize);
        assert!(
            ug.edges()
                .enumerate()
                .all(|(i, &(u, v))| (u, v) == (i % 5, i % 7))
        );
        assert_eq!(u_fast.read_u32(), Some(99));

        let mut invalid = Scanner::new("0 1 2 1 0");
        assert!(
            EdgeListGraphScanner::<UsizeU32, u32>::new(2, 2)
                .mscan(&mut invalid)
                .is_none()
        );
        let mut invalid = Scanner::new("4294967296 1 1");
        assert!(
            EdgeListGraphScanner::<UsizeU32, u32>::new(2, 1)
                .mscan(&mut invalid)
                .is_none()
        );
    }
}
