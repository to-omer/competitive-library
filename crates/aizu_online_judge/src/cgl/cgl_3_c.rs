use competitive::{
    geometry::{Containment, Polygon},
    num::Complex,
    prelude::*,
};

#[verify::aizu_online_judge("CGL_3_C", include("polygon"))]
pub fn cgl_3_c(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, ps: [Complex<i64>; n], q);
    for _ in 0..q {
        sc!(p: Complex<i64>);
        pp!(match Polygon(&ps).locate(p) {
            Containment::Outside => 0,
            Containment::Boundary => 1,
            Containment::Inside => 2,
        });
    }
}
