use competitive::prelude::*;
use competitive::{
    algebra::{LinearOperation, RangeProductRangeUpdate},
    data_structure::{DaryAssignCompositeKernel, DaryLazySegmentTree, LazySegmentTree},
    num::mint_basic::MInt998244353 as M,
};

#[codesnip::entry("Query")]
competitive::define_struct_scan! {
    struct Query {
        t: BoundedInt<u32, 1>,
        l: BoundedInt<u32, 499_999>,
        r: BoundedInt<u32, 500_000>,
        x: u32,
        #[when(t == 0)]
        y: u32,
    }
}

#[verify::library_checker(
    "range_set_range_composite",
    include("LazySegmentTree", "LinearOperation", "MInt")
)]
pub fn range_set_range_composite(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q, functions: [(M, M); iter n]);
    let mut seg =
        LazySegmentTree::<RangeProductRangeUpdate<LinearOperation<M>>>::from_keys(functions);
    for _ in 0..q {
        sc!(t: u8, l: BoundedInt<usize, 499_999>, r: BoundedInt<usize, 500_000>);
        if t == 0 {
            sc!(a: M, b: M);
            seg.update(l..r, Some((a, b)));
        } else {
            sc!(x: M);
            let ((a, b), _) = seg.fold(l..r);
            pp!(a * x + b);
        }
    }
}

#[verify::library_checker(
    "range_set_range_composite",
    include("DaryAssignCompositeKernel", "Query"),
    huge_pages
)]
pub fn range_set_range_composite_dary(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q, functions: [(u32, u32); iter n]);
    let mut seg = DaryLazySegmentTree::<DaryAssignCompositeKernel>::from_keys(
        functions.map(|(a, b)| (M::new_unchecked(a), M::new_unchecked(b))),
    );
    sc!(queries: [Query; q]);
    for (i, &Query { t, l, r, x, y }) in queries.iter().enumerate() {
        if let Some(next) = queries.get(i + 4) {
            seg.prefetch(next.l as usize);
            seg.prefetch(next.r as usize - 1);
        }
        if t == 0 {
            seg.update(
                l as usize..r as usize,
                (M::new_unchecked(x), M::new_unchecked(y)),
            );
        } else {
            let (a, b) = seg.fold(l as usize..r as usize);
            pp!(a * M::new_unchecked(x) + b);
        }
    }
}
