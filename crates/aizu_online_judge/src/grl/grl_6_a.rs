use competitive::graph::DinicBuilder;
use competitive::prelude::*;

#[verify::aizu_online_judge("GRL_6_A", include("Dinic"))]
pub fn grl_6_a(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(vs, es, edges: [(BoundedInt<usize, 99>, BoundedInt<usize, 99>, BoundedInt<u64, 10_000>); iter es]);
    let mut builder = DinicBuilder::new(vs, es);
    builder.extend(edges);
    let graph = builder.gen_graph();
    let mut dinic = builder.build(&graph);
    pp!(dinic.maximum_flow(0, vs - 1));
}
