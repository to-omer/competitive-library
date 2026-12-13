use competitive::{geometry::Line, num::Complex, prelude::*};

#[verify::aizu_online_judge("CGL_2_A", include("Line"))]
pub fn cgl_2_a(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(q);
    for _ in 0..q {
        sc!(a: Complex<i64>, b: Complex<i64>, c: Complex<i64>, d: Complex<i64>);
        let x = Line::new(a, b);
        let y = Line::new(c, d);
        pp!(if x.is_parallel(&y) {
            2
        } else if x.is_orthogonal(&y) {
            1
        } else {
            0
        });
    }
}
