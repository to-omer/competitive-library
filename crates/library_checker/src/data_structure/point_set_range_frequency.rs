use competitive::data_structure::RangeFrequency;
use competitive::prelude::*;

#[codesnip::entry("Query")]
competitive::define_enum_scan! {
    enum Query: BoundedInt<usize, 1> {
        0 => Set { k: BoundedInt<usize, 199_999>, v: i32 }
        1 => Query { l: BoundedInt<usize, 200_000>, r: BoundedInt<usize, 200_000>, x: i32 }
    }
}

#[verify::library_checker(
    "point_set_range_frequency",
    include("Query", "RangeFrequency"),
    huge_pages
)]
pub fn point_set_range_frequency(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q, a: [i32; n]);
    let mut rf = RangeFrequency::new(a);
    for _ in 0..q {
        sc!(query: Query);
        match query {
            Query::Set { k, v } => {
                rf.set(k, v);
            }
            Query::Query { l, r, x } => {
                rf.query(l..r, x);
            }
        }
    }
    let results = rf.execute();
    pp!(@lf @it results);
}
