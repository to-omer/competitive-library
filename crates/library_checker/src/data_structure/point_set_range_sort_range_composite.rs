use competitive::prelude::*;
use competitive::{
    algebra::LinearOperation, data_structure::SortableSegmentTree,
    num::mint_basic::MInt998244353 as M,
};

#[codesnip::entry("Query", include("MInt"))]
competitive::define_enum_scan! {
    enum Query: BoundedInt<u32, 3> {
        0 => Set { i: usize, p: u32, ab: (M, M) }
        1 => Apply { l: usize, r: usize, x: M }
        2 => Ascending { l: usize, r: usize }
        3 => Descending { l: usize, r: usize }
    }
}

#[verify::library_checker(
    "point_set_range_sort_range_composite",
    include("LinearOperation", "MInt", "Query", "SortableSegmentTree"),
    huge_pages
)]
pub fn point_set_range_sort_range_composite(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q, a: [(u32, (M, M)); iter n]);
    let mut seg = SortableSegmentTree::<_, LinearOperation<M>>::from_keys(a);
    for _ in 0..q {
        sc!(query: Query);
        match query {
            Query::Set { i, p, ab } => seg.set(i, p, ab),
            Query::Apply { l, r, x } => {
                let (a, b) = seg.fold(l..r);
                pp!(a * x + b);
            }
            Query::Ascending { l, r } => seg.sort(l..r),
            Query::Descending { l, r } => seg.sort_descending(l..r),
        }
    }
}
