use competitive::{
    geometry::Circle,
    num::{Complex, Zero},
    prelude::*,
};

#[verify::aizu_online_judge("CGL_7_H", include("Circle"), eps = "1e-8")]
pub fn cgl_7_h(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, r: f64, ps: [Complex<f64>; n]);
    pp!(Circle::new(Complex::zero(), r).intersection_area_with_polygon(&ps));
}
