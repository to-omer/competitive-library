use competitive::{
    geometry::{Approx, Circle, Line},
    num::Complex,
    prelude::*,
};

#[verify::aizu_online_judge("CGL_7_D", include("Circle"), eps = "1e-8")]
pub fn cgl_7_d(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(c: Complex<f64>, r: f64, n);
    let circle = Circle::new(c, r);
    for _ in 0..n {
        sc!(a: Complex<f64>, b: Complex<f64>);
        let (mut p, mut q) = circle.line_intersections(&Line::new(a, b)).unwrap();
        if p.map(Approx) > q.map(Approx) {
            std::mem::swap(&mut p, &mut q);
        }
        pp!(@tup p, @tup q);
    }
}
