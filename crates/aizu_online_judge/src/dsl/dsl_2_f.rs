use competitive::prelude::*;
use competitive::{algebra::RangeMinRangeUpdate, data_structure::LazySegmentTree};

#[codesnip::entry("Query")]
competitive::define_enum_scan! {
    enum Query: BoundedInt<usize, 1> {
        0 => Update { s: BoundedInt<usize, 99_999>, t: BoundedInt<usize, 99_999>, x: i32 }
        1 => Fold { s: BoundedInt<usize, 99_999>, t: BoundedInt<usize, 99_999> }
    }
}

#[verify::aizu_online_judge("DSL_2_F", include("LazySegmentTree", "Query"))]
pub fn dsl_2_f(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q);
    let mut seg = LazySegmentTree::<RangeMinRangeUpdate<_>>::new(n);
    for _ in 0..q {
        sc!(query: Query);
        match query {
            Query::Update { s, t, x } => {
                seg.update(s..t + 1, Some(x));
            }
            Query::Fold { s, t } => {
                pp!(seg.fold(s..t + 1));
            }
        }
    }
}
