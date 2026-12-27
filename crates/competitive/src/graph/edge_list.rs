use std::{marker::PhantomData, ops::Range, slice::Iter};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub enum DirectedEdge {}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub enum UndirectedEdge {}

pub type DirectedEdgeListGraph = EdgeListGraph<DirectedEdge>;
pub type UndirectedEdgeListGraph = EdgeListGraph<UndirectedEdge>;

#[derive(Clone, Debug)]
/// Graph represented by a list of edges.
pub struct EdgeListGraph<D> {
    vsize: usize,
    edges: Vec<(usize, usize)>,
    _marker: PhantomData<fn() -> D>,
}
impl<D> EdgeListGraph<D> {
    /// Construct empty graph.
    pub fn new(vsize: usize) -> Self {
        Self {
            vsize,
            edges: Vec::new(),
            _marker: PhantomData,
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
    pub fn from_edges<V>(vsize: usize, edges: impl IntoIterator<Item = (V, V)>) -> Self
    where
        V: TryInto<usize>,
    {
        let edges = edges
            .into_iter()
            .map(|(u, v)| (u.try_into().ok().unwrap(), v.try_into().ok().unwrap()))
            .collect();
        Self {
            vsize,
            edges,
            _marker: PhantomData,
        }
    }

    pub fn into_edges(self) -> Vec<(usize, usize)> {
        self.edges
    }
}
impl<D> std::ops::Index<usize> for EdgeListGraph<D> {
    type Output = (usize, usize);
    fn index(&self, index: usize) -> &Self::Output {
        &self.edges[index]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_edges() {
        let n = u32::MAX as usize;
        let edges = [(u32::MAX - 1, 0), (0, 0), (1, 0), (1, 0)];
        let graph = DirectedEdgeListGraph::from_edges(n, edges);
        let expected = [(n - 1, 0), (0, 0), (1, 0), (1, 0)];
        assert_eq!(graph.vertices(), 0..n);
        assert_eq!(graph.into_edges(), expected);
    }
}
