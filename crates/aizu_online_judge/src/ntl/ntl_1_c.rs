use competitive::math::lcm;
use competitive::prelude::*;

#[verify::aizu_online_judge("NTL_1_C", include("lcm"))]
pub fn ntl_1_c(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, a: [u64; iter n]);
    pp!(a.fold(1, lcm));
}
