use competitive::prelude::*;
use competitive::{algebra::AdditiveOperation, data_structure::Accumulate};

#[verify::library_checker("static_range_sum", include("Accumulate", "AdditiveOperation"))]
pub fn static_range_sum(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q, a: [BoundedInt<i64, 1_000_000_000>; iter n]);
    let acc: Accumulate<AdditiveOperation<i64>> = a.collect();
    sc!(lr: [(BoundedInt<usize, 499_999>, BoundedInt<usize, 500_000>); iter q]);
    pp!(@lf @it lr.map(|(l, r)| acc.fold(l..r)));
}
