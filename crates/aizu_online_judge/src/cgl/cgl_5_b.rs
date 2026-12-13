use competitive::{geometry::MinimumEnclosingCircle, num::Complex, prelude::*};

#[verify::aizu_online_judge("CGL_5_B", include("Circle"), eps = "1e-8")]
pub fn cgl_5_b(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, ps: [Complex<f64>; n]);
    let c = MinimumEnclosingCircle::from_points(ps).unwrap().circle();
    pp!(@tup c.center, c.radius);
}
