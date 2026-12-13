use competitive::{geometry::ConvexHull, num::Complex, prelude::*};

#[verify::aizu_online_judge("CGL_4_B", include("ConvexHull"), eps = "1e-8")]
pub fn cgl_4_b(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, ps: [Complex<f64>; n]);
    pp!(ConvexHull::from_points(ps)
        .squared_diameter()
        .unwrap()
        .sqrt());
}
