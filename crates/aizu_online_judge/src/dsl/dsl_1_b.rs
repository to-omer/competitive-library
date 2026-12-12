use competitive::prelude::*;
use competitive::{algebra::AdditiveOperation, data_structure::PotentializedUnionFind};

#[codesnip::entry("Query")]
competitive::define_enum_scan! {
    enum Query: BoundedInt<usize, 1> {
        0 => Unite { x: BoundedInt<usize, 99_999>, y: BoundedInt<usize, 99_999>, w: BoundedInt<i64, 10_000> }
        1 => Diff { x: BoundedInt<usize, 99_999>, y: BoundedInt<usize, 99_999> }
    }
}

#[verify::aizu_online_judge("DSL_1_B", include("AdditiveOperation", "Query", "UnionFind"))]
pub fn dsl_1_b(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q);
    let mut uf = PotentializedUnionFind::<AdditiveOperation<_>>::new(n);
    for _ in 0..q {
        sc!(query: Query);
        match query {
            Query::Unite { x, y, w } => {
                uf.unite_with(x, y, w);
            }
            Query::Diff { x, y } => {
                if let Some(w) = uf.difference(x, y) {
                    pp!(w);
                } else {
                    pp!("?");
                }
            }
        }
    }
}
