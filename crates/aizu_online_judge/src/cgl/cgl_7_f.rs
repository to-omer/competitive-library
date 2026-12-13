use competitive::{
    geometry::{Approx, Circle},
    num::Complex,
    prelude::*,
};

#[verify::aizu_online_judge("CGL_7_F", include("Circle"), eps = "1e-8")]
pub fn cgl_7_f(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(a: Complex<f64>, c: Complex<f64>, r: f64);
    let (mut p, mut q) = Circle::new(c, r).tangent_points(a).unwrap();
    if p.map(Approx) > q.map(Approx) {
        std::mem::swap(&mut p, &mut q);
    }
    pp!(@tup p; @tup q);
}
