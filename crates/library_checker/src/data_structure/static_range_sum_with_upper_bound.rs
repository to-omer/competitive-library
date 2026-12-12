use competitive::prelude::*;
use competitive::{
    algebra::AdditiveOperation,
    data_structure::{RangeFoldWithUpperBound, WaveletMatrix},
};

#[verify::library_checker(
    "static_range_sum_with_upper_bound",
    include("AdditiveOperation", "RangeFoldWithUpperBound", "TupleOperation")
)]
pub fn static_range_sum_with_upper_bound(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q, a: [u32; iter n]);
    type M = (AdditiveOperation<i64>, AdditiveOperation<i64>);
    let mut fold: RangeFoldWithUpperBound<_, M> =
        RangeFoldWithUpperBound::new(a.map(|a| (a, (1, i64::from(a)))));
    for _ in 0..q {
        sc!(l: BoundedInt<usize, 500_000>, r: BoundedInt<usize, 500_000>, x: u32);
        fold.query(l..r, x);
    }
    pp!(@ittup fold.execute());
}

#[verify::library_checker(
    "static_range_sum_with_upper_bound",
    include("AdditiveOperation", "WaveletMatrix")
)]
pub fn static_range_sum_with_upper_bound_wavelet_matrix(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q, a: [BoundedInt<i64, 1_000_000_000>; n], queries: [(BoundedInt<usize, 500_000>, BoundedInt<usize, 500_000>, BoundedInt<i64, 1_000_000_000>); iter q]);
    let weights = a.clone();
    let wm = WaveletMatrix::new(a);
    let fold = wm.build_fold::<AdditiveOperation<i64>>(&weights);
    let results = fold.fold_lessthan_batch_with_count(queries.map(|(l, r, x)| (x + 1, l..r)));
    for (count, sum) in results {
        pp!(count, sum);
    }
}
