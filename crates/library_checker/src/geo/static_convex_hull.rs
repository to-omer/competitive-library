use competitive::{geometry::ConvexHull, num::Complex, prelude::*};

#[verify::library_checker("static_convex_hull", include("ConvexHull"), huge_pages)]
pub fn static_convex_hull(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(t);
    for _ in 0..t {
        sc!(n, ps: [Complex<BoundedInt<i64, 1_000_000_000>>; n]);
        let hull = ConvexHull::from_points(ps).into_vec();
        pp!(hull.len());
        for p in hull {
            pp!(@tup p);
        }
    }
}
