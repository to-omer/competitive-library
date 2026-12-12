use competitive::prelude::*;
use competitive::{
    algebra::{RangeSumRangeLinear, RangeSumRangeLinearMod32},
    data_structure::{ImplicitAvlTree, ImplicitSplayTree, ImplicitTreap, SqrtReversibleLazyVec},
    num::mint_basic::MInt998244353 as M,
};

#[codesnip::entry("Query", include("MInt"))]
competitive::define_enum_scan! {
    enum Query: BoundedInt<usize, 4> {
        0 => Insert { i: BoundedInt<usize, 999_999>, x: M }
        1 => Remove { i: BoundedInt<usize, 999_998> }
        2 => Reverse { l: BoundedInt<usize, 999_998>, r: BoundedInt<usize, 999_999> }
        3 => Update { l: BoundedInt<usize, 999_998>, r: BoundedInt<usize, 999_999>, bc: (M, M) }
        4 => Fold { l: BoundedInt<usize, 999_998>, r: BoundedInt<usize, 999_999> }
    }
}

#[verify::library_checker(
    "dynamic_sequence_range_affine_range_sum",
    include("ImplicitTreap", "Query"),
    huge_pages
)]
pub fn dynamic_sequence_range_affine_range_sum(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q, a: [M; iter n]);

    let mut seq = ImplicitTreap::<RangeSumRangeLinear<M>>::with_capacity(n + q);
    seq.extend(a);
    for _ in 0..q {
        sc!(query: Query);
        match query {
            Query::Insert { i, x } => {
                seq.insert(i, x);
            }
            Query::Remove { i } => {
                seq.remove(i);
            }
            Query::Reverse { l, r } => {
                seq.reverse(l..r);
            }
            Query::Update { l, r, bc } => {
                seq.update(l..r, bc);
            }
            Query::Fold { l, r } => {
                pp!(seq.fold(l..r).0);
            }
        }
    }
}

#[verify::library_checker(
    "dynamic_sequence_range_affine_range_sum",
    include("ImplicitSplayTree", "RangeSumRangeLinearMod32", "Query"),
    huge_pages
)]
pub fn dynamic_sequence_range_affine_range_sum_implicit_splay_tree(
    reader: impl Read,
    writer: impl Write,
) {
    prepare_io!(reader, writer);
    sc!(n, q, a: [M; iter n]);

    let mut seq = ImplicitSplayTree::<RangeSumRangeLinearMod32<M>>::with_capacity(n + q);
    seq.extend(a);
    for _ in 0..q {
        sc!(query: Query);
        match query {
            Query::Insert { i, x } => {
                seq.insert(i, x);
            }
            Query::Remove { i } => {
                seq.remove(i);
            }
            Query::Reverse { l, r } => {
                seq.reverse(l..r);
            }
            Query::Update { l, r, bc } => {
                seq.update(l..r, bc);
            }
            Query::Fold { l, r } => {
                pp!(seq.fold(l..r).0);
            }
        }
    }
}

#[verify::library_checker(
    "dynamic_sequence_range_affine_range_sum",
    include("SqrtTree", "Query")
)]
pub fn dynamic_sequence_range_affine_range_sum_sqrt_vec(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q, a: [M; iter n]);
    let mut seq: SqrtReversibleLazyVec<RangeSumRangeLinear<_>> = a.collect();
    for _ in 0..q {
        sc!(query: Query);
        match query {
            Query::Insert { i, x } => seq.insert(i, x),
            Query::Remove { i } => {
                seq.remove(i);
            }
            Query::Reverse { l, r } => seq.reverse(l..r),
            Query::Update { l, r, bc } => seq.update(l..r, bc),
            Query::Fold { l, r } => pp!(seq.fold(l..r).0),
        }
    }
}

#[verify::library_checker(
    "dynamic_sequence_range_affine_range_sum",
    include("ImplicitAvlTree", "RangeSumRangeLinearMod32", "Query"),
    huge_pages
)]
pub fn dynamic_sequence_range_affine_range_sum_implicit_avl_tree(
    reader: impl Read,
    writer: impl Write,
) {
    prepare_io!(reader, writer);
    sc!(n, q, a: [M; iter n]);
    let mut seq: ImplicitAvlTree<RangeSumRangeLinearMod32<M>> = a.collect();
    for _ in 0..q {
        sc!(query: Query);
        match query {
            Query::Insert { i, x } => seq.insert(i, x),
            Query::Remove { i } => {
                seq.remove(i);
            }
            Query::Reverse { l, r } => seq.reverse(l..r),
            Query::Update { l, r, bc } => seq.update(l..r, bc),
            Query::Fold { l, r } => pp!(seq.fold(l..r).0),
        }
    }
}
