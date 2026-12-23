use competitive::num::Decimal;
use competitive::prelude::*;

#[verify::aizu_online_judge("NTL_2_B", include("Decimal"))]
pub fn ntl_2_b(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(a: Decimal, b: Decimal);
    pp!(@fmt ("{}", a - b));
}
