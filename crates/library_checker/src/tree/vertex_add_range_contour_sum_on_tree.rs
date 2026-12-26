use competitive::prelude::*;
use competitive::{
    algebra::AdditiveOperation,
    tree::{ContourFoldQuery, XorLinkedRootedTreeScanner},
};

#[codesnip::entry("Query")]
competitive::define_enum_scan! {
    enum Query: BoundedInt<usize, 1> {
        0 => Add { p: BoundedInt<usize, 99_999>, x: BoundedInt<i64, 1_000_000_000> }
        1 => Sum { v: BoundedInt<usize, 99_999>, l: BoundedInt<usize, 99_999>, r: BoundedInt<usize, 100_000> }
    }
}

#[verify::library_checker(
    "vertex_add_range_contour_sum_on_tree",
    include("AdditiveOperation", "Query", "contour_query"),
    huge_pages
)]
pub fn vertex_add_range_contour_sum_on_tree(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q, a: [BoundedInt<i64, 1_000_000_000>; n],
        (tree, _): @XorLinkedRootedTreeScanner::<BoundedInt<usize, 99_999>, ()>::new(n, 0)
            .with_parent().with_xor_bottom_up_order(),
        queries: [Query; iter q]);
    let answers = tree.contour_fold_batch::<AdditiveOperation<_>>(
        &a,
        queries.map(|query| match query {
            Query::Add { p, x } => ContourFoldQuery::Add { v: p, x },
            Query::Sum { v, l, r } => ContourFoldQuery::Fold { v, l, r },
        }),
    );
    pp!(@lf @it answers);
}

#[verify::library_checker(
    "vertex_add_range_contour_sum_on_tree",
    include("AdditiveOperation", "Query", "contour_query"),
    huge_pages
)]
pub fn vertex_add_range_contour_sum_on_tree_online(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q, a: [BoundedInt<i64, 1_000_000_000>; n],
        (tree, _): @XorLinkedRootedTreeScanner::<BoundedInt<usize, 99_999>, ()>::new(n, 0)
            .with_parent().with_xor_bottom_up_order());
    let cq = tree.contour_query_range();
    let mut fold = cq.build_point_add::<AdditiveOperation<_>>(&a);
    for _ in 0..q {
        sc!(query: Query);
        match query {
            Query::Add { p, x } => fold.update(p, x),
            Query::Sum { v, l, r } => pp!(fold.fold(v, l, r)),
        }
    }
}
