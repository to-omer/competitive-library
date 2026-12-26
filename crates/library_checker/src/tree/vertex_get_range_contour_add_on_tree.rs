use competitive::prelude::*;
use competitive::{
    algebra::AdditiveOperation,
    data_structure::BinaryIndexedTree,
    tree::{ContourAddQuery, XorLinkedRootedTreeScanner},
};

#[codesnip::entry("Query")]
competitive::define_enum_scan! {
    enum Query: BoundedInt<usize, 1> {
        0 => Add { v: BoundedInt<usize, 99_999>, l: BoundedInt<usize, 99_999>, r: BoundedInt<usize, 100_000>, x: BoundedInt<i64, 1_000_000_000> }
        1 => Get { v: BoundedInt<usize, 99_999> }
    }
}

#[verify::library_checker(
    "vertex_get_range_contour_add_on_tree",
    include("AdditiveOperation", "Query", "contour_query"),
    huge_pages
)]
pub fn vertex_get_range_contour_add_on_tree(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q, a: [BoundedInt<i64, 1_000_000_000>; n],
        (tree, _): @XorLinkedRootedTreeScanner::<BoundedInt<usize, 99_999>, ()>::new(n, 0)
            .with_parent().with_xor_bottom_up_order(),
        queries: [Query; iter q]);
    let answers = tree.contour_add_batch::<AdditiveOperation<_>>(
        &a,
        queries.map(|query| match query {
            Query::Add { v, l, r, x } => ContourAddQuery::Add { v, l, r, x },
            Query::Get { v } => ContourAddQuery::Get { v },
        }),
    );
    pp!(@lf @it answers);
}

#[verify::library_checker(
    "vertex_get_range_contour_add_on_tree",
    include("AdditiveOperation", "BinaryIndexedTree", "Query", "contour_query"),
    huge_pages
)]
pub fn vertex_get_range_contour_add_on_tree_online(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q, a: [BoundedInt<i64, 1_000_000_000>; n],
        (tree, _): @XorLinkedRootedTreeScanner::<BoundedInt<usize, 99_999>, ()>::new(n, 0)
            .with_parent().with_xor_bottom_up_order());
    let cq = tree.contour_query_range();
    let mut bits: Vec<BinaryIndexedTree<AdditiveOperation<_>>> = cq
        .component_sizes()
        .map(|n| BinaryIndexedTree::new(n + 1))
        .collect();
    for _ in 0..q {
        sc!(query: Query);
        match query {
            Query::Add { v, l, r, x } => cq.for_each_contour_range(v, l, r, |c, start, end| {
                bits[c].update(start, x);
                bits[c].update(end, -x);
            }),
            Query::Get { v } => {
                let mut ans = a[v];
                cq.for_each_index(v, |c, i| ans += bits[c].accumulate(i));
                pp!(ans);
            }
        }
    }
}
