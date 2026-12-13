use competitive::{geometry::closest_pair, num::Complex, prelude::*};

#[verify::aizu_online_judge("CGL_5_A", include("closest_pair"), eps = "1e-8")]
pub fn cgl_5_a(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, ps: [Complex<f64>; n]);
    let (i, j) = closest_pair(&ps).unwrap();
    pp!((ps[i] - ps[j]).abs());
}
