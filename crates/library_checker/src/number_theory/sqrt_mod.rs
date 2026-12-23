use competitive::math::mod_sqrt_batch;
use competitive::prelude::*;

#[verify::library_checker("sqrt_mod", include("mod_sqrt_batch"))]
pub fn sqrt_mod(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(q, yp: [(u32, u32); q]);
    for root in mod_sqrt_batch(&yp) {
        if let Some(x) = root {
            pp!(x);
        } else {
            pp!("-1");
        }
    }
}
