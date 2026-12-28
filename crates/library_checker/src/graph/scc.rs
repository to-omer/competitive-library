use competitive::graph::DirectedEdgeListGraphScanner;
use competitive::prelude::*;

#[verify::library_checker("scc", include("StronglyConnectedComponent"), huge_pages)]
pub fn scc(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, m, (graph, _): @DirectedEdgeListGraphScanner::<BoundedInt<usize, 499_999>>::new(n, m));
    let scc = graph.strongly_connected_components();
    pp!(scc.size());
    for group in scc.components() {
        pp!(@sized_words group);
    }
}
