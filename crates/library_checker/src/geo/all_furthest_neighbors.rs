use competitive::{geometry::Polygon, num::Complex, prelude::*};

#[verify::library_checker("all_furthest_neighbors", include("all_furthest_neighbors"))]
pub fn all_furthest_neighbors(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(t);
    for _ in 0..t {
        sc!(n, ps: [Complex<BoundedInt<i64, 1_000_000_000>>; n]);
        pp!(@it Polygon(&ps).furthest_neighbors());
    }
}
