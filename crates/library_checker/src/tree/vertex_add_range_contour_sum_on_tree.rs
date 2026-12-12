use competitive::prelude::*;
use competitive::{algebra::AdditiveOperation, graph::TreeGraphScanner};

#[codesnip::entry("Query")]
competitive::define_enum_scan! {
    enum Query: BoundedInt<usize, 1> {
        0 => Add { p: BoundedInt<usize, 99_999>, x: BoundedInt<i64, 1_000_000_000> }
        1 => Sum { v: BoundedInt<usize, 99_999>, l: BoundedInt<usize, 99_999>, r: BoundedInt<usize, 100_000> }
    }
}

#[verify::library_checker(
    "vertex_add_range_contour_sum_on_tree",
    include("AdditiveOperation", "Query", "centroid_decomposition")
)]
pub fn vertex_add_range_contour_sum_on_tree(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q, a: [BoundedInt<i64, 1_000_000_000>; n], (graph, _): @TreeGraphScanner::<BoundedInt<usize, 99_999>, ()>::new(n));
    let cq = graph.contour_query_range();
    let mut fold = cq.build_point_add::<AdditiveOperation<_>>(&a);
    for _ in 0..q {
        sc!(query: Query);
        match query {
            Query::Add { p, x } => {
                fold.update(p, x);
            }
            Query::Sum { v, l, r } => {
                pp!(fold.fold(v, l, r));
            }
        }
    }
}
