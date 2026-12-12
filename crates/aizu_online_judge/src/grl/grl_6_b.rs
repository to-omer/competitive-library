use competitive::graph::PrimalDualBuilder;
use competitive::prelude::*;

#[verify::aizu_online_judge("GRL_6_B", include("PrimalDual"))]
pub fn grl_6_b(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(vs, es, f: u64, edges: [(BoundedInt<usize, 99>, BoundedInt<usize, 99>, BoundedInt<u64, 1_000>, BoundedInt<i64, 1_000>); iter es]);
    let mut builder = PrimalDualBuilder::new(vs, es);
    builder.extend(edges);
    let graph = builder.gen_graph();
    let mut pd = builder.build(&graph);
    let (flow, cost) = pd.minimum_cost_flow_limited(0, vs - 1, f);
    pp!(if flow < f { -1 } else { cost });
}
