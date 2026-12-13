use competitive::{geometry::LineSegment, num::Complex, prelude::*};

#[verify::aizu_online_judge("CGL_2_C", include("Line"), eps = "1e-8")]
pub fn cgl_2_c(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(q);
    for _ in 0..q {
        sc!(a: Complex<f64>, b: Complex<f64>, c: Complex<f64>, d: Complex<f64>);
        let x = LineSegment::new(a, b);
        let y = LineSegment::new(c, d);
        let p = x.intersection(&y).unwrap();
        pp!(@tup p);
    }
}
