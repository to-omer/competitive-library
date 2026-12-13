use competitive::{geometry::Triangle, num::Complex, prelude::*};

#[verify::aizu_online_judge("CGL_7_C", include("triangle"), eps = "1e-8")]
pub fn cgl_7_c(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(a: Complex<f64>, b: Complex<f64>, c: Complex<f64>);
    let circle = Triangle(a, b, c).circumcircle().unwrap();
    pp!(@tup circle.center, circle.radius);
}
