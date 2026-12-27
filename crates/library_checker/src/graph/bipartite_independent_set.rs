use competitive::graph::BipartiteMatching;
use competitive::prelude::*;

#[verify::library_checker("bipartite_independent_set", include("BipartiteMatching"))]
pub fn bipartite_independent_set(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(l, r, m, ab: [(BoundedInt<usize, 99_999>, BoundedInt<usize, 99_999>); m]);
    let mut bm = BipartiteMatching::from_edges(l, r, &ab);
    let (left, right) = bm.maximum_independent_set();
    let size = left.len() + right.len();
    pp!(size; @it left.into_iter().chain(right.into_iter().map(|v| v + l)));
}
