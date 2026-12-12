use competitive::prelude::*;
use competitive::{
    algebra::AdditiveOperation, data_structure::BinaryIndexedTree, graph::UndirectedSparseGraph,
};

#[codesnip::entry("Query")]
competitive::define_enum_scan! {
    enum Query: BoundedInt<usize, 1> {
        0 => Add { v: BoundedInt<usize, 99_999>, w: BoundedInt<i64, 10_000> }
        1 => Get { u: BoundedInt<usize, 99_999> }
    }
}

#[verify::aizu_online_judge(
    "GRL_5_D",
    include("AdditiveOperation", "BinaryIndexedTree", "EulerTour", "Query")
)]
pub fn grl_5_d(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n);
    let mut edges = Vec::with_capacity(n - 1);
    for u in 0..n {
        sc!(k, children: [BoundedInt<usize, 99_999>; iter k]);
        edges.extend(children.map(|v| (u, v)));
    }
    let graph = UndirectedSparseGraph::from_edges(n, edges);
    let et = graph.path_euler_tour_builder(0).build();
    let mut bit = BinaryIndexedTree::<AdditiveOperation<_>>::new(et.size);

    sc!(q);
    sc!(queries: [Query; iter q]);
    for query in queries {
        match query {
            Query::Add { v, w } => {
                et.update(v, w, -w, |k, x| bit.update(k, x));
            }
            Query::Get { u } => {
                let ans = et.fold(u, |k| bit.accumulate(k));
                pp!(ans);
            }
        }
    }
}
