use competitive::prelude::*;
use competitive::{
    algorithm::SliceSortExt,
    data_structure::{DaryAffineSumKernel, DaryLazySegmentTree},
    num::{Zero, mint_basic::MInt998244353 as M},
};

#[codesnip::entry("Query", include("MInt"))]
competitive::define_enum_scan! {
    #[derive(Clone, Copy)]
    enum Query: u8 {
        0 => Update { l: u32, r: u32, bc: (M, M) }
        1 => Fold { l: u32, r: u32 }
    }
}

#[verify::library_checker(
    "range_affine_range_sum_large_array",
    include("DaryAffineSumKernel", "Query", "sort"),
    huge_pages
)]
pub fn range_affine_range_sum_large_array(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(_n: u32, q, queries: [Query; q]);
    let mut endpoints: Vec<_> = queries
        .iter()
        .enumerate()
        .flat_map(|(i, &query)| {
            let (Query::Update { l, r, .. } | Query::Fold { l, r }) = query;
            [(l, 2 * i as u32), (r, 2 * i as u32 + 1)]
        })
        .collect();
    endpoints.radix_sort_by_key(|&(x, _)| x);
    let mut positions = vec![[0usize; 2]; q];
    let mut values = Vec::new();
    for (x, i) in endpoints {
        if values.last() != Some(&x) {
            values.push(x);
        }
        positions[i as usize / 2][i as usize % 2] = values.len() - 1;
    }
    let mut seg = DaryLazySegmentTree::<DaryAffineSumKernel<true>>::from_keys(
        values.windows(2).map(|w| (M::zero(), M::from(w[1] - w[0]))),
    );
    for (query, [l, r]) in queries.into_iter().zip(positions) {
        match query {
            Query::Update { bc, .. } => seg.update(l..r, bc),
            Query::Fold { .. } => pp!(seg.fold(l..r)),
        }
    }
}
