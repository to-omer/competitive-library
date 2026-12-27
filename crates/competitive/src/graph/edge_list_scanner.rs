use super::{
    DecimalField, DirectedEdge, EdgeListGraph, MarkedScan, Scan, ScanSource, UndirectedEdge,
};
use std::marker::PhantomData;

type Marker<T> = PhantomData<fn() -> T>;

pub type DirectedEdgeListGraphScanner<U, T = ()> = EdgeListGraphScanner<U, T, DirectedEdge>;
pub type UndirectedEdgeListGraphScanner<U, T = ()> = EdgeListGraphScanner<U, T, UndirectedEdge>;

pub struct EdgeListGraphScanner<U, T, D> {
    vsize: usize,
    esize: usize,
    _marker: Marker<(U, T, D)>,
}

impl<U, T, D> EdgeListGraphScanner<U, T, D> {
    pub fn new(vsize: usize, esize: usize) -> Self {
        Self {
            vsize,
            esize,
            _marker: PhantomData,
        }
    }
}

impl<U, T, D> MarkedScan for EdgeListGraphScanner<U, T, D>
where
    U: Scan<Output = usize>,
    T: Scan,
{
    type Output = (EdgeListGraph<D>, Vec<<T as Scan>::Output>);
    fn mscan<I: ScanSource>(self, iter: &mut I) -> Option<Self::Output> {
        if self.esize == 0 {
            iter.skip_whitespace();
        }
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
        let marker = || DirectedEdgeListGraphScanner::<UsizeU32, u32>::new(7, records as usize);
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
        let (ug, uw) = UndirectedEdgeListGraphScanner::<usize>::new(7, records as usize)
            .mscan(&mut u_fast)
            .unwrap();
        assert_eq!(uw.len(), records as usize);
        assert!(
            ug.edges()
                .enumerate()
                .all(|(i, &(u, v))| (u, v) == (i % 5, i % 7))
        );
        assert_eq!(u_fast.read_u32(), Some(99));

        let mut blank = unsafe { FastInput::from_slice(b"\n7                 ") };
        let (graph, _) = DirectedEdgeListGraphScanner::<usize>::new(3, 0)
            .mscan(&mut blank)
            .unwrap();
        assert_eq!(graph.edges_size(), 0);
        assert_eq!(blank.read_u32(), Some(7));

        let mut invalid = Scanner::new("0 1 2 1 0");
        assert!(
            DirectedEdgeListGraphScanner::<UsizeU32, u32>::new(2, 2)
                .mscan(&mut invalid)
                .is_none()
        );
        let mut invalid = Scanner::new("4294967296 1 1");
        assert!(
            DirectedEdgeListGraphScanner::<UsizeU32, u32>::new(2, 1)
                .mscan(&mut invalid)
                .is_none()
        );
    }
}
