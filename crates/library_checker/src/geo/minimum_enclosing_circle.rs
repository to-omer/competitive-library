use competitive::{geometry::MinimumEnclosingCircle, num::Complex, prelude::*};

#[verify::library_checker("minimum_enclosing_circle", include("Circle"))]
pub fn minimum_enclosing_circle(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, ps: [Complex<BoundedInt<i64, 10_000>>; n]);
    let c = MinimumEnclosingCircle::from_points(ps.clone()).unwrap();
    let ans: String = ps
        .into_iter()
        .map(|p| if c.compare(p).is_eq() { '1' } else { '0' })
        .collect();
    pp!(ans);
}
