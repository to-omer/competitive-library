use competitive::graph::UndirectedSparseGraph;
use competitive::prelude::*;

#[verify::aizu_online_judge("GRL_5_C", include("EulerTour"), huge_pages)]
pub fn grl_5_c(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n);
    let mut edges = Vec::with_capacity(n - 1);
    for u in 0..n {
        sc!(k, children: [BoundedInt<usize, 99_999>; iter k]);
        edges.extend(children.map(|v| (u, v)));
    }
    let tree = UndirectedSparseGraph::from_edges(n, edges);
    let lca = tree.lca(0);
    sc!(q, uv: [(BoundedInt<usize, 99_999>, BoundedInt<usize, 99_999>); iter q]);
    pp!(@lf @it uv.map(|(u, v)| lca.lca(u, v)));
}
