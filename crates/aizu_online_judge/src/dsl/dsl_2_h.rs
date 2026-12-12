use competitive::prelude::*;
use competitive::{algebra::RangeMinRangeAdd, data_structure::LazySegmentTree};

#[codesnip::entry("Query")]
competitive::define_enum_scan! {
    enum Query: BoundedInt<usize, 1> {
        0 => Add { s: BoundedInt<usize, 99_999>, t: BoundedInt<usize, 99_999>, x: BoundedInt<i64, 1_000> }
        1 => Min { s: BoundedInt<usize, 99_999>, t: BoundedInt<usize, 99_999> }
    }
}

#[verify::aizu_online_judge("DSL_2_H", include("LazySegmentTree", "Query"))]
pub fn dsl_2_h(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q);
    let mut seg = LazySegmentTree::<RangeMinRangeAdd<_>>::from_keys(std::iter::repeat_n(0, n));
    for _ in 0..q {
        sc!(query: Query);
        match query {
            Query::Add { s, t, x } => {
                seg.update(s..t + 1, x);
            }
            Query::Min { s, t } => {
                pp!(seg.fold(s..t + 1));
            }
        }
    }
}
