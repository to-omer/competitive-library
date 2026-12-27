use competitive::prelude::*;
use competitive::{
    algebra::AdditiveOperation,
    data_structure::{PointAddRectangleFold, WaveletMatrix},
};

#[verify::library_checker(
    "static_range_sum_with_upper_bound",
    include("AdditiveOperation", "RectangleFold", "TupleOperation"),
    huge_pages
)]
pub fn static_range_sum_with_upper_bound(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q, a: [BoundedInt<u32, 1_000_000_000>; iter n]);
    let mut fold =
        PointAddRectangleFold::<_, _, (AdditiveOperation<i64>, AdditiveOperation<i64>)>::with_capacity(n, q);
    for (i, y) in a.enumerate() {
        fold.add(i as u32, y, (1, i64::from(y)));
    }
    sc!(queries: [(BoundedInt<u32, 500_000>, BoundedInt<u32, 500_000>, BoundedInt<u32, 1_000_000_000>); iter q]);
    for (l, r, x) in queries {
        fold.query(l..r, ..=x);
    }
    pp!(@ittup fold.execute().into_iter().map(|(count, sum)| (count as u32, sum as u64)));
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
