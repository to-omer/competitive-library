use competitive::{geometry::Polygon, num::Complex, prelude::*};

#[verify::aizu_online_judge("CGL_3_B", include("polygon"))]
pub fn cgl_3_b(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, ps: [Complex<i64>; n]);
    pp!(u8::from(Polygon(&ps).is_convex()));
}
