use competitive::{geometry::manhattan_mst, num::Complex, prelude::*};

#[verify::library_checker("manhattanmst", include("manhattan_mst"))]
pub fn manhattanmst(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, ps: [Complex<BoundedInt<i64, 1_000_000_000>>; n]);
    let (weight, tree) = manhattan_mst(&ps);
    pp!(weight);
    for (i, j) in tree {
        pp!(i, j);
    }
}
