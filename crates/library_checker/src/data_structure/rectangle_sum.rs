use competitive::prelude::*;
use competitive::{algebra::AdditiveOperation, data_structure::PointAddRectangleFold};

#[verify::library_checker(
    "rectangle_sum",
    include("AdditiveOperation", "RectangleFold"),
    huge_pages
)]
pub fn rectangle_sum(reader: impl Read, writer: impl Write) {
    prepare_io!(buffered; reader, writer);
    sc!(n, q, xyw: [(u32, u32, BoundedInt<i64, 1_000_000_000>); iter n]);
    let mut fold = PointAddRectangleFold::<_, _, AdditiveOperation<i64>>::with_capacity(n, q);
    for (x, y, w) in xyw {
        fold.add(x, y, w);
    }
    sc!(queries: [(u32, u32, u32, u32); iter q]);
    for (l, d, r, u) in queries {
        fold.query(l..r, d..u);
    }
    pp!(@lf @it fold.execute());
}
