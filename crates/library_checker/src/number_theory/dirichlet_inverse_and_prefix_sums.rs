use competitive::algebra::AddMulOperation;
use competitive::math::DirichletPrefixSums;
use competitive::num::montgomery::MInt998244353 as M;
use competitive::prelude::*;

#[verify::library_checker(
    "dirichlet_inverse_and_prefix_sums",
    include("DirichletPrefixSums", "montgomery"),
    huge_pages
)]
pub fn dirichlet_inverse_and_prefix_sums(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(t);
    for _ in 0..t {
        sc!(n: BoundedInt<u64, 1_000_000_000_000>);
        let len = DirichletPrefixSums::<M>::quotients(n).count();
        sc!(f: [M; len]);
        let f = DirichletPrefixSums::from_vec(n, f);
        let g = f.dirichlet_inverse::<AddMulOperation<_>>(f[1].inv());
        pp!(@words g.as_slice());
    }
}
