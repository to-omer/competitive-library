use competitive::math::euler_phi;
use competitive::prelude::*;

#[verify::aizu_online_judge("NTL_1_D", include("prime_factors"))]
pub fn ntl_1_d(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n: u64);
    pp!(euler_phi(n));
}
