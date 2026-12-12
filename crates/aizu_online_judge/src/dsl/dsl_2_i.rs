use competitive::prelude::*;
use competitive::{algebra::RangeSumRangeUpdate, data_structure::LazySegmentTree};

#[codesnip::entry("Query")]
competitive::define_enum_scan! {
    enum Query: BoundedInt<usize, 1> {
        0 => Update { s: BoundedInt<usize, 99_999>, t: BoundedInt<usize, 99_999>, x: BoundedInt<i64, 1_000> }
        1 => Sum { s: BoundedInt<usize, 99_999>, t: BoundedInt<usize, 99_999> }
    }
}

#[verify::aizu_online_judge("DSL_2_I", include("LazySegmentTree", "Query"))]
pub fn dsl_2_i(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q);
    let mut seg = LazySegmentTree::<RangeSumRangeUpdate<_>>::from_keys(std::iter::repeat_n(0, n));
    for _ in 0..q {
        sc!(query: Query);
        match query {
            Query::Update { s, t, x } => {
                seg.update(s..t + 1, Some(x));
            }
            Query::Sum { s, t } => {
                pp!(seg.fold(s..t + 1).0);
            }
        }
    }
}
