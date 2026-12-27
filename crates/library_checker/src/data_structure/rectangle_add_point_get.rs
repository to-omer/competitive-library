use competitive::prelude::*;
use competitive::{algebra::AdditiveOperation, data_structure::RectangleAddPointGet};

#[codesnip::entry("Query")]
competitive::define_enum_scan! {
    enum Query: u8 {
        0 => Add { l: u32, d: u32, r: u32, u: u32, w: BoundedInt<i64, 1_000_000_000> }
        1 => Get { x: u32, y: u32 }
    }
}

#[verify::library_checker(
    "rectangle_add_point_get",
    include("AdditiveOperation", "Query", "RectangleFold"),
    huge_pages
)]
pub fn rectangle_add_point_get(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q, rectangles: [(u32, u32, u32, u32, BoundedInt<i64, 1_000_000_000>); iter n]);
    let mut get = RectangleAddPointGet::<_, _, AdditiveOperation<i64>>::with_capacity(n, q);
    for (l, d, r, u, w) in rectangles {
        get.add(l..r, d..u, w);
    }
    sc!(queries: [Query; iter q]);
    for query in queries {
        match query {
            Query::Add { l, d, r, u, w } => get.add(l..r, d..u, w),
            Query::Get { x, y } => {
                get.query(x, y);
            }
        }
    }
    pp!(@lf @it get.execute());
}
