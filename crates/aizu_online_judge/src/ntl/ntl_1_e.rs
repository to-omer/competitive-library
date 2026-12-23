use competitive::math::extgcd;
use competitive::prelude::*;

#[verify::aizu_online_judge("NTL_1_E", include("extgcd"))]
pub fn ntl_1_e(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(a: i64, b: i64);
    let (_, x, y) = extgcd(a, b);
    if a == b {
        pp!(0, 1);
    } else {
        pp!(x, y);
    }
}
