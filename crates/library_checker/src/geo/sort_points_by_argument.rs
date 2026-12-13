use competitive::{num::Complex, prelude::*};

#[verify::library_checker("sort_points_by_argument", include("Complex"), huge_pages)]
pub fn sort_points_by_argument(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, mut ps: [Complex<BoundedInt<i64, 1_000_000_000>>; n]);
    ps.sort_unstable_by(|&a, &b| a.cmp_by_arg(b));
    for p in ps {
        pp!(@tup p);
    }
}
