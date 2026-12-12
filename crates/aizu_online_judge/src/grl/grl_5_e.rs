use competitive::prelude::*;
use competitive::{
    algebra::RangeSumRangeAdd, data_structure::LazySegmentTree, graph::UndirectedSparseGraph,
};

#[codesnip::entry("Query")]
competitive::define_enum_scan! {
    enum Query: BoundedInt<usize, 1> {
        0 => Add { v: BoundedInt<usize, 99_999>, w: BoundedInt<u64, 10_000> }
        1 => Get { u: BoundedInt<usize, 99_999> }
    }
}

#[verify::aizu_online_judge(
    "GRL_5_E",
    include("HeavyLightDecomposition", "LazySegmentTree", "Query")
)]
pub fn grl_5_e(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n);
    let mut edges = Vec::with_capacity(n - 1);
    for u in 0..n {
        sc!(k, children: [BoundedInt<usize, 99_999>; iter k]);
        edges.extend(children.map(|v| (u, v)));
    }
    let graph = UndirectedSparseGraph::from_edges(n, edges);
    let hld = graph.hld(0);
    let mut seg = LazySegmentTree::<RangeSumRangeAdd<_>>::from_keys(std::iter::repeat_n(0u64, n));

    sc!(q);
    for _ in 0..q {
        sc!(query: Query);
        match query {
            Query::Add { v, w } => {
                hld.path_edges(0, v, |l, r| seg.update(l..r, w));
            }
            Query::Get { u } => {
                let mut ans = 0;
                hld.path_edges(0, u, |l, r| ans += seg.fold(l..r).0);
                pp!(ans);
            }
        }
    }
}
