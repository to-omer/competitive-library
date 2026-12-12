use competitive::prelude::*;
use competitive::{algebra::RangeSumRangeAdd, data_structure::LazySegmentTree};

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
