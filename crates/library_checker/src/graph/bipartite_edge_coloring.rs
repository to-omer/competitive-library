use competitive::graph::bipartite_edge_coloring as bipartite_edge_coloring_library;
use competitive::prelude::*;

#[verify::library_checker(
    "bipartite_edge_coloring",
    include("bipartite_edge_coloring"),
    huge_pages
)]
pub fn bipartite_edge_coloring(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(l, r, m, edges: [BoundedInt<u32, 99_999>; 2 * m]);
    let (edges, _) = edges.as_chunks();
    let (degree, colors) =
        bipartite_edge_coloring_library(l, r, edges.iter().map(|&[u, v]| (u as usize, v as usize)));
    pp!(degree; @it colors);
}
