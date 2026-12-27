use competitive::graph::DirectedEdgeListGraphScanner;
use competitive::prelude::*;

#[verify::library_checker("cycle_detection", include("cycle_detection"), huge_pages)]
pub fn cycle_detection(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, m, (graph, _): @DirectedEdgeListGraphScanner::<BoundedInt<usize, 499_999>>::new(n, m));
    if let Some(ids) = graph.cycle_detection() {
        pp!(@lf ids.len(), @it ids);
    } else {
        pp!(-1);
    }
}
