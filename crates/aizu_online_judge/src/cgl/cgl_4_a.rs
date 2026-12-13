use competitive::{geometry::convex_hull_boundary, num::Complex, prelude::*};

#[verify::aizu_online_judge("CGL_4_A", include("ConvexHull"))]
pub fn cgl_4_a(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, ps: [Complex<i64>; n]);
    let mut hull = convex_hull_boundary(ps);
    let first = (0..hull.len())
        .min_by_key(|&i| hull[i].transpose())
        .unwrap();
    hull.rotate_left(first);
    pp!(hull.len());
    for p in hull {
        pp!(@tup p);
    }
}
