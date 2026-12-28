use competitive::graph::UndirectedEdgeListGraphScanner;
use competitive::prelude::*;

#[verify::library_checker(
    "chordal_graph_recognition",
    include("chordal_graph_recognition"),
    huge_pages
)]
pub fn chordal_graph_recognition(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, m, (graph, _): @UndirectedEdgeListGraphScanner::<BoundedInt<usize, 199_999>>::new(n, m));
    match graph.perfect_elimination_order() {
        Ok(order) => pp!("YES"; @words order),
        Err(cycle) => pp!("NO"; cycle.len(); @words cycle),
    }
}
