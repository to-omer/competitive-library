use competitive::prelude::*;
use competitive::{
    algorithm::SliceSortExt,
    data_structure::{
        AffineFraction, DaryInvertibleCompositeKernel, DarySegmentTree, InvertibleAffine,
    },
    num::mint_basic::MInt998244353 as M,
};

#[verify::library_checker(
    "point_set_range_composite_large_array",
    include("DaryInvertibleCompositeKernel", "sort"),
    huge_pages
)]
pub fn point_set_range_composite_large_array(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(_n: u32, q, queries: [[u32; const 4]; q]);
    // The low two bits of an endpoint's id are 0 for a set, 1 for l and 3 for r.
    let mut endpoints = Vec::with_capacity(2 * q);
    let mut keys = Vec::new();
    for (i, &[kind, p, a, b]) in queries.iter().enumerate() {
        let id = 4 * i as u32;
        endpoints.push((p, id + kind));
        if kind == 0 {
            keys.push(InvertibleAffine::new(
                M::new_unchecked(a),
                M::new_unchecked(b),
            ));
        } else {
            endpoints.push((a, id + 3));
        }
    }
    endpoints.radix_sort_by_key(|&(x, _)| x);
    let mut positions = vec![[0u32; 2]; q];
    let mut last = None;
    let mut count = 0;
    let mut rank = 0;
    // Equal endpoints share a rank. Only positions that are ever set need a leaf.
    for (x, id) in endpoints {
        if last != Some(x) {
            last = Some(x);
            rank = count;
        }
        if id % 4 == 0 {
            count = rank + 1;
        }
        positions[id as usize / 4][id as usize / 2 % 2] = rank;
    }
    InvertibleAffine::prepare(&mut keys);
    let mut seg = DarySegmentTree::<DaryInvertibleCompositeKernel>::new(count as usize);
    let mut keys = keys.into_iter();
    let answers =
        AffineFraction::apply_many(queries.iter().enumerate().filter_map(|(i, query)| {
            if let Some(&[l, r]) = positions.get(i + 4) {
                seg.prefetch(l as usize);
                seg.prefetch(r as usize);
            }
            let [l, r] = positions[i].map(|x| x as usize);
            if query[0] == 0 {
                seg.set(l, keys.next().unwrap());
                None
            } else {
                Some((seg.fold_by_prefix(l..r), M::new_unchecked(query[3])))
            }
        }));
    pp!(@words answers);
}
