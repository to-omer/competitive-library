use competitive::data_structure::WaveletMatrix;
use competitive::prelude::*;

#[verify::library_checker("range_kth_smallest", include("WaveletMatrix"))]
pub fn range_kth_smallest(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q, a: [BoundedInt<usize, 1_000_000_000>; n], queries: [(BoundedInt<usize, 199_999>, BoundedInt<usize, 200_000>, BoundedInt<usize, 199_999>); iter q]);
    let wm = WaveletMatrix::new(a);
    let results = wm.quantile_batch(queries.map(|(l, r, k)| (l..r, k)));
    pp!(@lf @it results);
}
