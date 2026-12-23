use competitive::math::two_square_sum_batch;
use competitive::prelude::*;

#[verify::library_checker("two_square_sum", include("two_square_sum"))]
pub fn two_square_sum(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(q, values: [u64; iter q]);
    for pairs in two_square_sum_batch(values) {
        pp!(pairs.len());
        for (x, y) in pairs {
            pp!(x, y);
        }
    }
}
