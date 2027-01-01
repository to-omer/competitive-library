use competitive::prelude::*;
use competitive::{
    algebra::LinearAct,
    data_structure::{DaryAffinePointKernel, DaryDualSegmentTree, DualSegmentTree},
    num::mint_basic::MInt998244353 as M,
};

#[codesnip::entry("Query", include("MInt"))]
competitive::define_struct_scan! {
    struct Query {
        t: BoundedInt<u32, 1>,
        l: u32,
        #[when(t == 0)]
        r: u32,
        #[when(t == 0)]
        bc: (M, M),
    }
}

#[verify::library_checker(
    "range_affine_point_get",
    include("DaryAffinePointKernel", "Query"),
    huge_pages
)]
pub fn range_affine_point_get(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q, a: [M; iter n]);
    let mut seg = DaryDualSegmentTree::<DaryAffinePointKernel>::from_keys(a);
    sc!(queries: [Query; q]);
    for (i, &Query { t, l, r, bc }) in queries.iter().enumerate() {
        if let Some(next) = queries.get(i + 10) {
            seg.prefetch(next.l as usize);
            seg.prefetch(next.r.saturating_sub(1) as usize);
        }
        if t == 0 {
            seg.update(l as usize..r as usize, bc);
        } else {
            pp!(seg.get(l as usize));
        }
    }
}

#[verify::library_checker("range_affine_point_get", include("DualSegmentTree", "Query"))]
pub fn range_affine_point_get_dual(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q, a: [M; iter n]);
    let mut seg = DualSegmentTree::<LinearAct<_>>::from_keys(a);
    for _ in 0..q {
        sc!(Query { t, l, r, bc }: Query);
        if t == 0 {
            seg.update(l as usize..r as usize, bc);
        } else {
            pp!(seg.get(l as usize));
        }
    }
}
