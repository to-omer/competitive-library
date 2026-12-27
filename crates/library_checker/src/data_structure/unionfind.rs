use competitive::data_structure::UnionFind;
use competitive::prelude::*;

#[verify::library_checker("unionfind", include("UnionFind"), huge_pages)]
pub fn unionfind(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q);
    let mut uf = UnionFind::new(n);
    for _ in 0..q {
        sc!(t: BoundedInt<usize, 1>, u: BoundedInt<usize, 199_999>, v: BoundedInt<usize, 199_999>);
        if t == 0 {
            uf.unite(u, v);
        } else {
            pp!(uf.same(u, v) as u8);
        }
    }
}
