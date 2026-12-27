use competitive::prelude::*;
use competitive::{algebra::AdditiveOperation, graph::OfflineDynamicConnectivity};

#[codesnip::entry("Query")]
competitive::define_enum_scan! {
    enum Query: BoundedInt<usize, 3> {
        0 => Link { u: BoundedInt<usize, 299_999>, v: BoundedInt<usize, 299_999> }
        1 => Cut { u: BoundedInt<usize, 299_999>, v: BoundedInt<usize, 299_999> }
        2 => Add { v: BoundedInt<usize, 299_999>, x: BoundedInt<i64, 1_000_000_000> }
        3 => Sum { v: BoundedInt<usize, 299_999> }
    }
}

#[verify::library_checker(
    "dynamic_graph_vertex_add_component_sum",
    include("Query", "OfflineDynamicConnectivity", "AdditiveOperation"),
    huge_pages
)]
pub fn dynamic_graph_vertex_add_component_sum(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q, a: [BoundedInt<i64, 1_000_000_000>; iter n]);
    let mut graph: OfflineDynamicConnectivity<AdditiveOperation<i64>> = a.collect();
    for _ in 0..q {
        sc!(query: Query);
        match query {
            Query::Link { u, v } => graph.link(u, v),
            Query::Cut { u, v } => graph.cut(u, v),
            Query::Add { v, x } => graph.add_vertex(v, x),
            Query::Sum { v } => graph.push_fold_component(v),
        }
    }
    for sum in graph.solve() {
        pp!(sum);
    }
}
