use competitive::data_structure::RangeAddRangeExtremum;
use competitive::prelude::*;

#[codesnip::entry("Query")]
competitive::define_struct_scan! {
    struct Query {
        t: BoundedInt<u32, 1>,
        l: BoundedInt<u32, 499_999>,
        r: BoundedInt<u32, 500_000>,
        #[when(t == 0)]
        x: BoundedInt<i32, 1_000_000_000>,
    }
}

#[verify::library_checker(
    "range_add_range_min",
    include("RangeAddRangeExtremum", "Query"),
    huge_pages
)]
pub fn range_add_range_min(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q, a: [BoundedInt<i64, 1_000_000_000>; iter n]);
    let mut seg = RangeAddRangeExtremum::<i64>::from_keys(a);
    sc!(queries: [Query; q]);
    for (i, &Query { t, l, r, x }) in queries.iter().enumerate() {
        if let Some(next) = queries.get(i + 6) {
            seg.prefetch(next.l as usize);
            seg.prefetch(next.r as usize - 1);
        }
        let range = l as usize..r as usize;
        if t == 0 {
            seg.update(range, i64::from(x));
        } else {
            pp!(seg.fold(range));
        }
    }
}
