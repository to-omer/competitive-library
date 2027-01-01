use competitive::prelude::*;
use competitive::{
    algebra::LinearOperation,
    data_structure::{
        AffineFraction, DaryInvertibleCompositeKernel, DarySegmentTree, InvertibleAffine,
        SegmentTree,
    },
    num::{One, Zero, mint_basic::MInt998244353 as M},
};

#[codesnip::entry("Query", include("MInt"))]
competitive::define_enum_scan! {
    enum Query: BoundedInt<usize, 1> {
        0 => Set { p: BoundedInt<usize, 499_999>, cd: (M, M) }
        1 => Apply { l: BoundedInt<usize, 499_999>, r: BoundedInt<usize, 500_000>, x: M }
    }
}

#[verify::library_checker(
    "point_set_range_composite",
    include("LinearOperation", "Query", "SegmentTree")
)]
pub fn point_set_range_composite(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q, ab: [(M, M); n]);
    let mut seg = SegmentTree::<LinearOperation<_>>::from_vec(ab);
    for _ in 0..q {
        sc!(query: Query);
        match query {
            Query::Set { p, cd } => {
                seg.set(p, cd);
            }
            Query::Apply { l, r, x } => {
                let (a, b) = seg.fold(l..r);
                pp!(a * x + b);
            }
        }
    }
}

#[verify::library_checker(
    "point_set_range_composite",
    include("DaryInvertibleCompositeKernel"),
    huge_pages
)]
pub fn point_set_range_composite_dary(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q, initial: [[u32; const 2]; n], queries: [[u32; const 4]; q]);
    let mut keys: Vec<_> = initial
        .into_iter()
        .map(|[a, b]| InvertibleAffine::new(M::new_unchecked(a), M::new_unchecked(b)))
        .collect();
    InvertibleAffine::prepare(&mut keys);
    let mut seg = DarySegmentTree::<DaryInvertibleCompositeKernel>::from_keys(keys.iter().copied());
    keys.resize(q, InvertibleAffine::new(M::one(), M::zero()));
    let mut updates = 0;
    for &[kind, _, a, b] in &queries {
        // A query's right endpoint is nonzero too. The next update overwrites this slot.
        keys[updates] = InvertibleAffine::new(M::new_unchecked(a), M::new_unchecked(b));
        updates += usize::from(kind == 0);
    }
    keys.truncate(updates);
    InvertibleAffine::prepare(&mut keys);
    let mut keys = keys.into_iter();
    let answers =
        AffineFraction::apply_many(queries.iter().enumerate().filter_map(|(i, query)| {
            if let Some(next) = queries.get(i + 4) {
                seg.prefetch(next[1] as usize);
                seg.prefetch((next[2] & 0u32.wrapping_sub(next[0])) as usize);
            }
            if query[0] == 0 {
                seg.set(query[1] as usize, keys.next().unwrap());
                None
            } else {
                Some((
                    seg.fold_by_prefix(query[1] as usize..query[2] as usize),
                    M::new_unchecked(query[3]),
                ))
            }
        }));
    pp!(@words answers);
}
