use competitive::prelude::*;
use competitive::{
    algebra::{Associative, DotProduct, Invertible, Magma, Unital},
    data_structure::PotentializedUnionFind,
    define_monoid,
    num::{One, Zero, mint_basic::MInt998244353 as M},
};

#[codesnip::entry("Query", include("MInt"))]
competitive::define_enum_scan! {
    enum Query: BoundedInt<usize, 1> {
        0 => Unite { u: BoundedInt<usize, 199_999>, v: BoundedInt<usize, 199_999>, x: [[M; const 2]; const 2] }
        1 => Diff { u: BoundedInt<usize, 199_999>, v: BoundedInt<usize, 199_999> }
    }
}

#[codesnip::entry("Sl2", include("algebra", "MInt", "ring", "zero_one"))]
define_monoid!(
    Sl2,
    [[M; 2]; 2],
    |a, b| a.map(|row| std::array::from_fn(|j| M::dot_product(&row, &[b[0][j], b[1][j]]))),
    [[M::one(), M::zero()], [M::zero(), M::one()]]
);

#[codesnip::entry("Sl2")]
impl Invertible for Sl2 {
    fn inverse(x: &Self::T) -> Self::T {
        [[x[1][1], -x[0][1]], [-x[1][0], x[0][0]]]
    }
}

#[verify::library_checker(
    "unionfind_with_potential_non_commutative_group",
    include("Query", "Sl2", "UnionFind"),
    huge_pages
)]
pub fn unionfind_with_potential_non_commutative_group(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q);
    let mut uf = PotentializedUnionFind::<Sl2>::new(n);
    for _ in 0..q {
        sc!(query: Query);
        match query {
            Query::Unite { u, v, x } => {
                let ok = uf.unite_with(v, u, x).is_some() || uf.difference(v, u) == Some(x);
                pp!(ok as u8);
            }
            Query::Diff { u, v } => {
                if let Some(diff) = uf.difference(v, u) {
                    pp!(@it diff.into_iter().flatten());
                } else {
                    pp!("-1");
                }
            }
        }
    }
}
