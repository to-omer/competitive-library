use competitive::{geometry::Line, num::Complex, prelude::*};

#[verify::aizu_online_judge("CGL_1_A", include("Line"), eps = "1e-8")]
pub fn cgl_1_a(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(a: Complex<f64>, b: Complex<f64>, q);
    let line = Line::new(a, b);
    for _ in 0..q {
        sc!(p: Complex<f64>);
        let r = line.projection(p);
        pp!(@tup r);
    }
}
