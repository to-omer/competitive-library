use competitive::graph::UndirectedEdgeListGraphScanner;
use competitive::prelude::*;

#[verify::library_checker("counting_c4", include("count_four_cycles"))]
pub fn counting_c4(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, m, (graph, _): @UndirectedEdgeListGraphScanner::<BoundedInt<usize, 299_999>>::new(n, m));
    pp!(@it graph.count_four_cycles_per_edge());
}
