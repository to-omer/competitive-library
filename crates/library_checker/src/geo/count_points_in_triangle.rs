use competitive::{geometry::TrianglePointCounter, num::Complex, prelude::*};

#[verify::library_checker("count_points_in_triangle", include("TrianglePointCounter"))]
pub fn count_points_in_triangle(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, ps: [Complex<BoundedInt<i64, 1_000_000_000>>; n]);
    sc!(m, qs: [Complex<BoundedInt<i64, 1_000_000_000>>; m]);
    let counter = TrianglePointCounter::new(ps, qs);
    sc!(q);
    for _ in 0..q {
        sc!(a: BoundedInt<usize, 499>, b: BoundedInt<usize, 499>, c: BoundedInt<usize, 499>);
        pp!(counter.count(a, b, c));
    }
}
