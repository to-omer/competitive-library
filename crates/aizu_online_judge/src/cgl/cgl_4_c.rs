use competitive::{
    geometry::{Line, Polygon},
    num::Complex,
    prelude::*,
};

#[verify::aizu_online_judge("CGL_4_C", include("polygon"), eps = "1e-8")]
pub fn cgl_4_c(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, ps: [Complex<f64>; n], q);
    for _ in 0..q {
        sc!(a: Complex<f64>, b: Complex<f64>);
        pp!(Polygon(&Polygon(&ps).clip_left(&Line::new(a, b))).twice_signed_area() / 2.0);
    }
}
