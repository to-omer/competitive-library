use competitive::math::prime_factors_flatten;
use competitive::prelude::*;

#[verify::aizu_online_judge("NTL_1_A", include("prime_factors"))]
pub fn ntl_1_a(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n: u64);
    pp!(@ns n, ":", @sp @it prime_factors_flatten(n));
}
