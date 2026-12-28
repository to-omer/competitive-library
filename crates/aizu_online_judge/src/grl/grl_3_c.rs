use competitive::graph::DirectedEdgeListGraphScanner;
use competitive::prelude::*;

#[verify::aizu_online_judge("GRL_3_C", include("StronglyConnectedComponent"))]
pub fn grl_3_c(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(vs, es, (graph, _): @DirectedEdgeListGraphScanner::<BoundedInt<usize, 9_999>>::new(vs, es));
    let ids = graph.strongly_connected_components().component_ids();
    sc!(q);
    for (u, v) in sv!([(BoundedInt<usize, 9_999>, BoundedInt<usize, 9_999>); iter q]) {
        pp!((ids[u] == ids[v]) as u32);
    }
}
