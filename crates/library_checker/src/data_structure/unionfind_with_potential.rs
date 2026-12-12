use competitive::prelude::*;
use competitive::{
    algebra::AdditiveOperation, data_structure::PotentializedUnionFind,
    num::montgomery::MInt998244353 as M,
};

#[codesnip::entry("Query", include("montgomery"))]
competitive::define_enum_scan! {
    enum Query: u8 {
        0 => Unite { u: BoundedInt<usize, 199_999>, v: BoundedInt<usize, 199_999>, x: M }
        1 => Diff { u: BoundedInt<usize, 199_999>, v: BoundedInt<usize, 199_999> }
    }
}

#[verify::library_checker(
    "unionfind_with_potential",
    include("AdditiveOperation", "Query", "UnionFind")
)]
pub fn unionfind_with_potential(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q);
    let mut uf = PotentializedUnionFind::<AdditiveOperation<M>>::new(n);
    for _ in 0..q {
        sc!(query: Query);
        match query {
            Query::Unite { u, v, x } => {
                if let Some(diff) = uf.difference(u, v) {
                    pp!((diff == x) as u8);
                } else {
                    uf.unite_with(u, v, x);
                    pp!("1");
                }
            }
            Query::Diff { u, v } => {
                if let Some(diff) = uf.difference(u, v) {
                    pp!(diff);
                } else {
                    pp!("-1");
                }
            }
        }
    }
}
