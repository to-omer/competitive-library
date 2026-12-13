use competitive::{geometry::Polygon, num::Complex, prelude::*};

#[verify::aizu_online_judge("CGL_3_A", include("polygon"))]
pub fn cgl_3_a(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, ps: [Complex<f64>; n]);
    pp!(@fmt ("{:.1}", Polygon(&ps).twice_signed_area() / 2.0));
}
