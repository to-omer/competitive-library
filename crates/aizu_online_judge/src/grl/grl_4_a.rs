use competitive::graph::DirectedEdgeListGraphScanner;
use competitive::prelude::*;

#[verify::aizu_online_judge("GRL_4_A", include("topological_sort"))]
pub fn grl_4_a(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(vs, es, (graph, _): @DirectedEdgeListGraphScanner::<BoundedInt<usize, 99>>::new(vs, es));
    pp!((graph.topological_sort().len() != vs) as u32);
}
