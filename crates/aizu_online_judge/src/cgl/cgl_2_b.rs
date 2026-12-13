use competitive::{geometry::LineSegment, num::Complex, prelude::*};

#[verify::aizu_online_judge("CGL_2_B", include("Line"))]
pub fn cgl_2_b(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(q);
    for _ in 0..q {
        sc!(a: Complex<i64>, b: Complex<i64>, c: Complex<i64>, d: Complex<i64>);
        let x = LineSegment::new(a, b);
        let y = LineSegment::new(c, d);
        pp!(u8::from(x.intersects(&y)));
    }
}
