use competitive::graph::DinicBuilder;
use competitive::prelude::*;

#[verify::aizu_online_judge("GRL_7_A", include("Dinic"))]
pub fn grl_7_a(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(xs, ys, es, edges: [(BoundedInt<usize, 99>, BoundedInt<usize, 99>); iter es]);
    let mut builder = DinicBuilder::new(xs + ys + 2, xs + ys + es);
    let s = xs + ys;
    let t = s + 1;
    for x in 0..xs {
        builder.add_edge(s, x, 1);
    }
    for y in 0..ys {
        builder.add_edge(y + xs, t, 1);
    }
    for (x, y) in edges {
        builder.add_edge(x, y + xs, 1);
    }
    let graph = builder.gen_graph();
    let mut dinic = builder.build(&graph);
    pp!(dinic.maximum_flow(s, t));
}
