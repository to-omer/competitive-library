use competitive::math::mod_tetration;
use competitive::prelude::*;

#[verify::library_checker("tetration_mod", include("carmichael_lambda"))]
pub fn tetration_mod(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(t);
    for _ in 0..t {
        sc!(a: u64, b: u64, m: u64);
        pp!(mod_tetration(a, b, m));
    }
}
