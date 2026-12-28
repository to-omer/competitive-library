use competitive::graph::UndirectedEdgeListGraphScanner;
use competitive::prelude::*;

#[verify::library_checker(
    "connected_components_of_complement_graph",
    include("complement_graph"),
    huge_pages
)]
pub fn connected_components_of_complement_graph(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, m, (graph, _): @UndirectedEdgeListGraphScanner::<BoundedInt<usize, 499_999>>::new(n, m));
    let components = graph.complement_connected_components();
    pp!(components.len());
    for component in components {
        pp!(@sized_words component);
    }
}
