use competitive::graph::two_edge_connected_components as two_edge_connected_components_library;
use competitive::prelude::*;

#[verify::library_checker(
    "two_edge_connected_components",
    include("biconnected_components"),
    huge_pages
)]
pub fn two_edge_connected_components(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, m, edges: [(BoundedInt<usize, 199_999>, BoundedInt<usize, 199_999>); iter m]);
    let groups = two_edge_connected_components_library(n, edges);
    pp!(groups.size());
    for group in groups.components() {
        pp!(@sized_words group);
    }
}
