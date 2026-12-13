use competitive::{geometry::euclidean_mst as euclidean_mst_library, num::Complex, prelude::*};

#[verify::library_checker("euclidean_mst", include("DelaunayTriangulation"))]
pub fn euclidean_mst(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, ps: [Complex<BoundedInt<i64, 10_000>>; n]);
    for (i, j) in euclidean_mst_library(&ps) {
        pp!(i, j);
    }
}
