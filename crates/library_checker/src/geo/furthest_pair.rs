use competitive::{geometry::furthest_pair as furthest_pair_library, num::Complex, prelude::*};

#[verify::library_checker("furthest_pair", include("furthest_pair"), huge_pages)]
pub fn furthest_pair(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(t);
    for _ in 0..t {
        sc!(n, ps: [Complex<BoundedInt<i64, 1_000_000_000>>; n]);
        let (i, j) = furthest_pair_library(&ps).unwrap();
        pp!(i, j);
    }
}
