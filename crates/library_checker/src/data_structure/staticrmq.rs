use competitive::prelude::*;
use competitive::{
    algebra::MinOperation,
    data_structure::{DisjointSparseTable, RangeMinimumQuery, SegmentTree, StaticRangeProduct},
};

#[verify::library_checker("staticrmq", include("DisjointSparseTable", "MinOperation"))]
pub fn staticrmq_disjoint_sparse_table(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q, a: [BoundedInt<u64, 1_000_000_000>; n], lr: [(BoundedInt<usize, 499_999>, BoundedInt<usize, 500_000>); iter q]);
    let table = DisjointSparseTable::<MinOperation<_>>::new(a);
    pp!(@lf @it lr.map(|(l, r)| table.fold(l, r)));
}

#[verify::library_checker("staticrmq", include("MinOperation", "SegmentTree"))]
pub fn staticrmq_segment_tree(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q, a: [BoundedInt<u64, 1_000_000_000>; n], lr: [(BoundedInt<usize, 499_999>, BoundedInt<usize, 500_000>); iter q]);
    let seg = SegmentTree::<MinOperation<_>>::from_vec(a);
    for (l, r) in lr {
        pp!(seg.fold(l..r));
    }
}

#[verify::library_checker("staticrmq", include("RangeMinimumQuery"))]
pub fn staticrmq_range_minimum_query(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q, a: [u64; n], lr: [(BoundedInt<usize, 499_999>, BoundedInt<usize, 500_000>); iter q]);
    let rmq = RangeMinimumQuery::new(a);
    pp!(@lf @it lr.map(|(l, r)| rmq.fold(l, r)));
}

#[verify::library_checker("staticrmq", include("MinOperation", "StaticRangeProduct"))]
pub fn staticrmq_static_range_product(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q, a: [BoundedInt<u64, 1_000_000_000>; n], lr: [(BoundedInt<usize, 499_999>, BoundedInt<usize, 500_000>); iter q]);
    let table = StaticRangeProduct::<MinOperation<_>>::new(a);
    pp!(@lf @it lr.map(|(l, r)| table.fold(l, r)));
}
