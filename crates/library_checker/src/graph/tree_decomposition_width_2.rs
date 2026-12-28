use competitive::graph::UndirectedEdgeListGraphScanner;
use competitive::prelude::*;

#[verify::library_checker(
    "tree_decomposition_width_2",
    include("tree_decomposition_width_2"),
    huge_pages
)]
pub fn tree_decomposition_width_2(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(_p: &str, _tw: &str, n, m, (graph, _): @UndirectedEdgeListGraphScanner::<BoundedInt<Usize1, 500_000>>::new(n, m));
    if let Some(tree) = graph.tree_decomposition_width_2() {
        pp!("s td", n, 2, n);
        for v in 0..n {
            pp!("b", v as u32 + 1, @it1 tree.bag(v));
        }
        for v in 0..n {
            if let Some(p) = tree.parent(v) {
                pp!(v as u32 + 1, p as u32 + 1);
            }
        }
    } else {
        pp!(-1);
    }
}
