use competitive::graph::UndirectedEdgeListGraphScanner;
use competitive::prelude::*;

#[verify::library_checker(
    "three_edge_connected_components",
    include("biconnected_components"),
    huge_pages
)]
pub fn three_edge_connected_components(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, m, (graph, _): @UndirectedEdgeListGraphScanner::<BoundedInt<usize, 199_999>>::new(n, m));
    let groups = graph.three_edge_connected_components();
    pp!(groups.size());
    for group in groups.components() {
        pp!(@sized_words group);
    }
}
