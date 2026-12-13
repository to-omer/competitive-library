use competitive::{
    geometry::{Circle, CircleRelation},
    num::Complex,
    prelude::*,
};

#[verify::aizu_online_judge("CGL_7_A", include("Circle"))]
pub fn cgl_7_a(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(a: Complex<f64>, r: f64, b: Complex<f64>, s: f64);
    let x = Circle::new(a, r);
    let y = Circle::new(b, s);
    pp!(match x.relation(&y) {
        CircleRelation::Separate => 4,
        CircleRelation::ExternallyTangent => 3,
        CircleRelation::Intersecting => 2,
        CircleRelation::InternallyTangent => 1,
        CircleRelation::Contained | CircleRelation::Coincident => 0,
    });
}
