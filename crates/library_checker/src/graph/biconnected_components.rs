use competitive::graph::biconnected_components as biconnected_components_library;
use competitive::prelude::*;

#[verify::library_checker(
    "biconnected_components",
    include("biconnected_components"),
    huge_pages
)]
pub fn biconnected_components(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, m, edges: [(BoundedInt<usize, 499_999>, BoundedInt<usize, 499_999>); iter m]);
    let blocks = biconnected_components_library(n, edges);
    pp!(blocks.size());
    for block in blocks.components() {
        pp!(@sized_words block);
    }
}
