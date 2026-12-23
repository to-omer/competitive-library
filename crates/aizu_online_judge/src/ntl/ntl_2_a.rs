use competitive::num::Decimal;
use competitive::prelude::*;

#[verify::aizu_online_judge("NTL_2_A", include("Decimal"))]
pub fn ntl_2_a(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(a: Decimal, b: Decimal);
    pp!(@fmt ("{}", a + b));
}
