use competitive::num::Complex;
use competitive::prelude::*;

#[verify::library_checker("gcd_of_gaussian_integers", include("gaussian_gcd"))]
pub fn gcd_of_gaussian_integers(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(t, pairs: [(i32, i32, i32, i32); iter t]);
    let pairs = pairs.map(|(a, b, c, d)| {
        (
            Complex::new(a as i64, b as i64),
            Complex::new(c as i64, d as i64),
        )
    });
    for g in Complex::gaussian_gcd_batch(pairs) {
        pp!(g.re, g.im);
    }
}
