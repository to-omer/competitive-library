use competitive::prelude::*;
use competitive::{
    algebra::RangeSumRangeLinear, data_structure::PersistentLazySegmentTree,
    num::mint_basic::MInt998244353 as M,
};

#[codesnip::entry("Query", include("MInt"))]
competitive::define_enum_scan! {
    enum Query: BoundedInt<u32, 2> {
        0 => Update { k: i32, l: usize, r: usize, bc: (M, M) }
        1 => Copy { k: i32, s: i32, l: usize, r: usize }
        2 => Fold { k: i32, l: usize, r: usize }
    }
}

#[verify::library_checker(
    "persistent_range_affine_range_sum",
    include("LazyMapMonoid", "MInt", "PersistentLazySegmentTree", "Query"),
    huge_pages
)]
pub fn persistent_range_affine_range_sum(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q, a: [M; iter n]);
    let mut seg = PersistentLazySegmentTree::<RangeSumRangeLinear<M>>::from_group_keys(a);
    let mut versions = vec![seg.base(); q + 1];
    for i in 1..=q {
        sc!(query: Query);
        match query {
            Query::Update { k, l, r, bc } => {
                versions[i] = seg.update(versions[(k + 1) as usize], l..r, bc);
            }
            Query::Copy { k, s, l, r } => {
                versions[i] =
                    seg.copy_range(versions[(k + 1) as usize], versions[(s + 1) as usize], l..r);
            }
            Query::Fold { k, l, r } => {
                pp!(seg.fold(versions[(k + 1) as usize], l..r).0);
            }
        }
    }
}
