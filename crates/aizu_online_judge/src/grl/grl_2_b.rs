use competitive::prelude::*;
use competitive::{algebra::AdditiveOperation, graph::DirectedEdgeListGraphScanner};

#[verify::aizu_online_judge(
    "GRL_2_B",
    include("AdditiveOperation", "minimum_spanning_arborescence")
)]
pub fn grl_2_b(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(vs, es, root, (graph, w): @DirectedEdgeListGraphScanner::<BoundedInt<usize, 99>, BoundedInt<i64, 10_000>>::new(vs, es));
    let res = graph.minimum_spanning_arborescence::<AdditiveOperation<_>, _>(root, |u| w[u]);
    pp!(res.unwrap().0);
}
