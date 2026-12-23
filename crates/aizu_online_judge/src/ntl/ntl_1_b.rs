use competitive::math::mod_pow;
use competitive::prelude::*;

#[verify::aizu_online_judge("NTL_1_B", include("mod_pow"))]
pub fn ntl_1_b(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(m: u64, n: u64);
    pp!(mod_pow(m, n, 1_000_000_007));
}
