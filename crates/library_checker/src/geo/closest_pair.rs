use competitive::{geometry::closest_pair_integer, num::Complex, prelude::*};

#[verify::library_checker("closest_pair", include("closest_pair_integer"), huge_pages)]
pub fn closest_pair(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(t);
    for _ in 0..t {
        sc!(n, ps: [Complex<BoundedInt<i64, 1_000_000_000>>; n]);
        let (i, j) = closest_pair_integer(&ps).unwrap();
        pp!(i, j);
    }
}
