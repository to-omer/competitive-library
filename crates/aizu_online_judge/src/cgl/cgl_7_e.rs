use competitive::{
    geometry::{Approx, Circle},
    num::Complex,
    prelude::*,
};

#[verify::aizu_online_judge("CGL_7_E", include("Circle"), eps = "1e-8")]
pub fn cgl_7_e(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(a: Complex<f64>, r: f64, b: Complex<f64>, s: f64);
    let x = Circle::new(a, r);
    let y = Circle::new(b, s);
    let (mut p, mut q) = x.circle_intersections(&y).unwrap();
    if p.map(Approx) > q.map(Approx) {
        std::mem::swap(&mut p, &mut q);
    }
    pp!(@tup p, @tup q);
}
