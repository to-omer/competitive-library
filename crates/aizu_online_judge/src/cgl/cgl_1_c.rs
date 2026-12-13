use competitive::{geometry::Ccw, num::Complex, prelude::*};

#[verify::aizu_online_judge("CGL_1_C", include("Ccw"))]
pub fn cgl_1_c(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(a: Complex<i64>, b: Complex<i64>, q);
    for _ in 0..q {
        sc!(p: Complex<i64>);
        pp!(match Ccw::new(a, b, p) {
            Ccw::CounterClockwise => "COUNTER_CLOCKWISE",
            Ccw::Clockwise => "CLOCKWISE",
            Ccw::OnlineBack => "ONLINE_BACK",
            Ccw::OnlineFront => "ONLINE_FRONT",
            Ccw::OnSegment => "ON_SEGMENT",
        });
    }
}
