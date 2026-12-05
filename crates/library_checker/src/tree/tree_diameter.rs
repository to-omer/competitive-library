use competitive::graph::EdgeListGraphScanner;
use competitive::prelude::*;
use competitive::tools::UsizeFromU32;

#[verify::library_checker("tree_diameter", include("tree_diameter"))]
pub fn tree_diameter(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, (graph, weights): @EdgeListGraphScanner::<UsizeFromU32, u32>::new(n, n - 1));
    let (diameter, path) = graph.tree_diameter(|&e| weights[e] as u64);
    pp!(diameter, path.len(); @it path);
}
