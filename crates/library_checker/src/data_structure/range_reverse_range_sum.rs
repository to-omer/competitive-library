use competitive::prelude::*;
use competitive::{
    algebra::{AdditiveOperation, EmptyActLazy},
    data_structure::{BlockSequence, ImplicitAvlTree, ImplicitSplayTree, ImplicitTreap},
};

#[codesnip::entry("Query")]
competitive::define_enum_scan! {
    enum Query: u8 {
        0 => Reverse { l: BoundedInt<usize, 200_000>, r: BoundedInt<usize, 200_000> }
        1 => Sum { l: BoundedInt<usize, 200_000>, r: BoundedInt<usize, 200_000> }
    }
}

#[verify::library_checker(
    "range_reverse_range_sum",
    include("BlockSequence", "Query"),
    huge_pages
)]
pub fn range_reverse_range_sum(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q, a: [BoundedInt<u32, 1_000_000_000>; iter n]);
    let mut seq: BlockSequence<u32, AdditiveOperation<i64>> = a.collect();
    for _ in 0..q {
        sc!(query: Query);
        match query {
            Query::Reverse { l, r } => seq.reverse(l..r),
            Query::Sum { l, r } => pp!(seq.fold(l..r)),
        }
    }
}

#[verify::library_checker(
    "range_reverse_range_sum",
    include("ImplicitTreap", "Query"),
    huge_pages
)]
pub fn range_reverse_range_sum_implicit_treap(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q, a: [BoundedInt<i64, 1_000_000_000>; iter n]);
    let mut seq = ImplicitTreap::<EmptyActLazy<AdditiveOperation<i64>>>::with_capacity(n);
    seq.extend(a);
    for _ in 0..q {
        sc!(query: Query);
        match query {
            Query::Reverse { l, r } => {
                seq.reverse(l..r);
            }
            Query::Sum { l, r } => {
                let ans = seq.fold(l..r);
                pp!(ans);
            }
        }
    }
}

#[verify::library_checker(
    "range_reverse_range_sum",
    include("ImplicitSplayTree", "Query"),
    huge_pages
)]
pub fn range_reverse_range_sum_implicit_splay_tree(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q, a: [BoundedInt<i64, 1_000_000_000>; iter n]);
    let mut seq = ImplicitSplayTree::<EmptyActLazy<AdditiveOperation<i64>>>::with_capacity(n);
    seq.extend(a);
    for _ in 0..q {
        sc!(query: Query);
        match query {
            Query::Reverse { l, r } => {
                seq.reverse(l..r);
            }
            Query::Sum { l, r } => {
                let ans = seq.fold(l..r);
                pp!(ans);
            }
        }
    }
}

#[verify::library_checker("range_reverse_range_sum", include("ImplicitAvlTree", "Query"))]
pub fn range_reverse_range_sum_implicit_avl_tree(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q, a: [BoundedInt<i64, 1_000_000_000>; iter n]);
    let mut seq: ImplicitAvlTree<EmptyActLazy<AdditiveOperation<i64>>, 320> = a.collect();
    for _ in 0..q {
        sc!(query: Query);
        match query {
            Query::Reverse { l, r } => seq.reverse(l..r),
            Query::Sum { l, r } => pp!(seq.fold(l..r)),
        }
    }
}
