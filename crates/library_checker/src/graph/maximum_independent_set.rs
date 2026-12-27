use competitive::graph::UndirectedEdgeListGraphScanner;
use competitive::prelude::*;

#[verify::library_checker("maximum_independent_set", include("maximum_independent_set"))]
pub fn maximum_independent_set(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, m, (graph, _): @UndirectedEdgeListGraphScanner::<BoundedInt<usize, 39>>::new(n, m));
    let set = graph.maximum_independent_set();
    pp!(set.len(); @it set);
}
