use competitive::data_structure::UnionFind;
use competitive::prelude::*;

#[codesnip::entry("Query")]
competitive::define_enum_scan! {
    enum Query: BoundedInt<usize, 1> {
        0 => Unite { u: BoundedInt<usize, 199_999>, v: BoundedInt<usize, 199_999> }
        1 => Same { u: BoundedInt<usize, 199_999>, v: BoundedInt<usize, 199_999> }
    }
}

#[verify::library_checker("unionfind", include("Query", "UnionFind"))]
pub fn unionfind(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q);
    let mut uf = UnionFind::new(n);
    for _ in 0..q {
        sc!(query: Query);
        match query {
            Query::Unite { u, v } => {
                uf.unite(u, v);
            }
            Query::Same { u, v } => {
                pp!(uf.same(u, v) as usize);
            }
        }
    }
}
