use competitive::data_structure::UnionFind;
use competitive::prelude::*;

#[codesnip::entry("Query")]
competitive::define_enum_scan! {
    enum Query: BoundedInt<usize, 1> {
        0 => Unite { x: BoundedInt<usize, 9_999>, y: BoundedInt<usize, 9_999> }
        1 => Same { x: BoundedInt<usize, 9_999>, y: BoundedInt<usize, 9_999> }
    }
}

#[verify::aizu_online_judge("DSL_1_A", include("Query", "UnionFind"))]
pub fn dsl_1_a(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q);
    let mut uf = UnionFind::new(n);
    for _ in 0..q {
        sc!(query: Query);
        match query {
            Query::Unite { x, y } => {
                uf.unite(x, y);
            }
            Query::Same { x, y } => {
                pp!((uf.same(x, y) as usize));
            }
        }
    }
}
