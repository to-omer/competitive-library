use competitive::math::prime_factors_flatten_batch;
use competitive::prelude::*;

#[verify::library_checker("factorize", include("prime_factors"))]
pub fn factorize(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(q);
    for x in prime_factors_flatten_batch(sv!([u64; iter q])) {
        pp!(x.len(), @it x);
    }
}
