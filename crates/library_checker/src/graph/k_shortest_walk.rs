use competitive::graph::DirectedEdgeListGraphScanner;
use competitive::prelude::*;

#[verify::library_checker("k_shortest_walk", include("k_shortest_walk"), huge_pages)]
pub fn k_shortest_walk(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, m, s, t, k, (graph, w): @DirectedEdgeListGraphScanner::<BoundedInt<usize, 299_999>, BoundedInt<u32, 10_000_000>>::new(n, m));
    let walks = graph.k_shortest_walk(s, t, k, |i| w[i]);
    pp!(@it walks.into_iter().map(|d| d as i64).chain(std::iter::repeat(-1)).take(k));
}
