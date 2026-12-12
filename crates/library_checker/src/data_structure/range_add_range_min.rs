use competitive::prelude::*;
use competitive::{algebra::RangeMinRangeAdd, data_structure::LazySegmentTree};

#[codesnip::entry("Query")]
competitive::define_enum_scan! {
    enum Query: u8 {
        0 => Add { l: BoundedInt<usize, 499_999>, r: BoundedInt<usize, 500_000>, x: BoundedInt<i64, 1_000_000_000> }
        1 => Min { l: BoundedInt<usize, 499_999>, r: BoundedInt<usize, 500_000> }
    }
}

#[verify::library_checker("range_add_range_min", include("LazySegmentTree", "Query"))]
pub fn range_add_range_min(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q, a: [BoundedInt<i64, 1_000_000_000>; iter n]);
    let mut seg = LazySegmentTree::<RangeMinRangeAdd<i64>>::from_keys(a);
    for _ in 0..q {
        sc!(query: Query);
        match query {
            Query::Add { l, r, x } => {
                seg.update(l..r, x);
            }
            Query::Min { l, r } => {
                let ans = seg.fold(l..r);
                pp!(ans);
            }
        }
    }
}
