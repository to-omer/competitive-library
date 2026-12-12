use competitive::prelude::*;
use competitive::{
    algebra::{RangeChminChmaxAdd, RangeSumRangeChminChmaxAdd},
    data_structure::LazySegmentTree,
    num::Saturating,
};

#[codesnip::entry("Query", include("integer"))]
competitive::define_enum_scan! {
    enum Query: BoundedInt<usize, 3> {
        0 => Chmin { l: BoundedInt<usize, 199_999>, r: BoundedInt<usize, 200_000>, b: Saturating<i64> }
        1 => Chmax { l: BoundedInt<usize, 199_999>, r: BoundedInt<usize, 200_000>, b: Saturating<i64> }
        2 => Add { l: BoundedInt<usize, 199_999>, r: BoundedInt<usize, 200_000>, b: BoundedInt<i64, 2_000_000_000_000> }
        3 => Sum { l: BoundedInt<usize, 199_999>, r: BoundedInt<usize, 200_000> }
    }
}

#[verify::library_checker("range_chmin_chmax_add_range_sum", include("LazySegmentTree", "Query"))]
pub fn range_chmin_chmax_add_range_sum(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q, a: [BoundedInt<i64, 1_000_000_000_000>; iter n]);
    let mut seg = LazySegmentTree::<RangeSumRangeChminChmaxAdd<Saturating<i64>>>::from_keys(
        a.map(Saturating),
    );
    for _ in 0..q {
        sc!(query: Query);
        match query {
            Query::Chmin { l, r, b } => {
                seg.update(l..r, RangeChminChmaxAdd::chmin(b));
            }
            Query::Chmax { l, r, b } => {
                seg.update(l..r, RangeChminChmaxAdd::chmax(b));
            }
            Query::Add { l, r, b } => {
                seg.update(l..r, RangeChminChmaxAdd::add(Saturating(b)));
            }
            Query::Sum { l, r } => {
                pp!(seg.fold(l..r).sum);
            }
        }
    }
}
