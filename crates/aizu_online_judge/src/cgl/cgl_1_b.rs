use competitive::{geometry::Line, num::Complex, prelude::*};

#[verify::aizu_online_judge("CGL_1_B", include("Line"), eps = "1e-8")]
pub fn cgl_1_b(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(a: Complex<f64>, b: Complex<f64>, q);
    let line = Line::new(a, b);
    for _ in 0..q {
        sc!(p: Complex<f64>);
        let r = line.reflection(p);
        pp!(@tup r);
    }
}
