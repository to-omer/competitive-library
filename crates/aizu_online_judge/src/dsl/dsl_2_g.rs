use competitive::prelude::*;
use competitive::{
    algebra::RangeSumRangeAdd,
    data_structure::{LazySegmentTree, RangeAddBinaryIndexedTree},
};

#[codesnip::entry("Query")]
competitive::define_enum_scan! {
    enum Query: BoundedInt<usize, 1> {
        0 => Add { s: BoundedInt<usize, 100_000>, t: BoundedInt<usize, 100_000>, x: BoundedInt<u64, 999> }
        1 => Sum { s: BoundedInt<usize, 100_000>, t: BoundedInt<usize, 100_000> }
    }
}

#[verify::aizu_online_judge("DSL_2_G", include("LazySegmentTree", "Query"))]
pub fn dsl_2_g(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q);
    let mut seg = LazySegmentTree::<RangeSumRangeAdd<_>>::from_keys(std::iter::repeat_n(0, n));
    for query in sv!([Query; iter q]) {
        match query {
            Query::Add { s, t, x } => {
                seg.update(s - 1..t, x);
            }
            Query::Sum { s, t } => {
                pp!(seg.fold(s - 1..t).0);
            }
        }
    }
}

#[verify::aizu_online_judge("DSL_2_G", include("RangeAddBinaryIndexedTree", "Query"), huge_pages)]
pub fn dsl_2_g_binary_indexed_tree(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q);
    let mut bit = RangeAddBinaryIndexedTree::new(n);
    for query in sv!([Query; iter q]) {
        match query {
            Query::Add { s, t, x } => bit.update(s - 1, t, x as i64),
            Query::Sum { s, t } => pp!(bit.fold(s - 1, t)),
        }
    }
}
