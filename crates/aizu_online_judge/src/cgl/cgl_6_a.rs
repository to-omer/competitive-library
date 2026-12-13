use competitive::{
    geometry::{LineSegment, count_orthogonal_intersections},
    num::Complex,
    prelude::*,
};

#[verify::aizu_online_judge("CGL_6_A", include("orthogonal_intersections"))]
pub fn cgl_6_a(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, segments: [(Complex<i64>, Complex<i64>); iter n]);
    pp!(count_orthogonal_intersections(
        segments.map(|(a, b)| LineSegment::new(a, b))
    ));
}
