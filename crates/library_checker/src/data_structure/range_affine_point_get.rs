use competitive::prelude::*;
use competitive::{
    algebra::LinearAct,
    data_structure::{DaryAffinePointKernel, DaryDualSegmentTree, DualSegmentTree},
    num::mint_basic::MInt998244353 as M,
};

#[codesnip::entry("Query", include("MInt"))]
competitive::define_enum_scan! {
    enum Query: BoundedInt<u32, 1> {
        0 => Update { l: u32, r: u32, bc: (M, M) }
        1 => Get { i: u32 }
    }
}

#[verify::library_checker("range_affine_point_get", include("DualSegmentTree", "Query"))]
pub fn range_affine_point_get(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q, a: [M; iter n]);
    let mut seg = DualSegmentTree::<LinearAct<_>>::from_keys(a);
    for _ in 0..q {
        sc!(query: Query);
        match query {
            Query::Update { l, r, bc } => seg.update(l as usize..r as usize, bc),
            Query::Get { i } => {
                pp!(seg.get(i as usize));
            }
        };
    }
}

#[verify::library_checker(
    "range_affine_point_get",
    include("DaryAffinePointKernel", "Query"),
    huge_pages
)]
pub fn range_affine_point_get_dary(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q, a: [M; iter n]);
    let mut seg = DaryDualSegmentTree::<DaryAffinePointKernel>::from_keys(a);
    sc!(queries: [Query; q]);
    for (i, query) in queries.iter().enumerate() {
        match queries.get(i + 4) {
            Some(&Query::Update { l, r, .. }) => {
                seg.prefetch(l as usize);
                seg.prefetch(r as usize - 1);
            }
            Some(&Query::Get { i }) => seg.prefetch(i as usize),
            None => {}
        }
        match *query {
            Query::Update { l, r, bc } => seg.update(l as usize..r as usize, bc),
            Query::Get { i } => pp!(seg.get(i as usize)),
        }
    }
}
