use competitive::graph::UndirectedEdgeListGraphScanner;
use competitive::prelude::*;

#[verify::library_checker(
    "cycle_detection_undirected",
    include("cycle_detection_undirected"),
    huge_pages
)]
pub fn cycle_detection_undirected(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, m, (graph, _): @UndirectedEdgeListGraphScanner::<BoundedInt<usize, 499_999>>::new(n, m));
    if let Some((vertices, ids)) = graph.cycle_detection() {
        pp!(ids.len(); @words vertices; @words ids);
    } else {
        pp!(-1);
    }
}
