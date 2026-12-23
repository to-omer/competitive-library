use competitive::algebra::{Magma, Nimber64};
use competitive::prelude::*;

#[verify::library_checker("nim_product_64", include("Nimber64"))]
pub fn nim_product_64(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(t);
    for _ in 0..t {
        sc!(a: u64, b: u64);
        pp!(Nimber64::operate(&a, &b));
    }
}
