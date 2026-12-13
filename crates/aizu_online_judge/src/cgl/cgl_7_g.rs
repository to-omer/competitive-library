use competitive::{
    geometry::{Approx, Circle},
    num::Complex,
    prelude::*,
};

#[verify::aizu_online_judge("CGL_7_G", include("Circle"), eps = "1e-8")]
pub fn cgl_7_g(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(a: Complex<f64>, r: f64, b: Complex<f64>, s: f64);
    let x = Circle::new(a, r);
    let y = Circle::new(b, s);
    let mut tangents = x.common_tangents(&y);
    tangents.sort_unstable_by_key(|(p, _)| p.map(Approx));
    for (p, _) in tangents {
        pp!(@tup p);
    }
}
