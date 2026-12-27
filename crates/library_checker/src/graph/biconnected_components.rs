use competitive::graph::UndirectedEdgeListGraphScanner;
use competitive::prelude::*;

#[verify::library_checker(
    "biconnected_components",
    include("biconnected_components"),
    huge_pages
)]
pub fn biconnected_components(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, m, (graph, _): @UndirectedEdgeListGraphScanner::<BoundedInt<usize, 499_999>>::new(n, m));
    let blocks = graph.biconnected_components();
    pp!(blocks.size());
    for block in blocks.components() {
        pp!(@sized_words block);
    }
}
