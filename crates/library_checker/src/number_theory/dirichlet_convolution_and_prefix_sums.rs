use competitive::algebra::AddMulOperation;
use competitive::math::DirichletPrefixSums;
use competitive::num::montgomery::MInt998244353 as M;
use competitive::prelude::*;

#[verify::library_checker(
    "dirichlet_convolution_and_prefix_sums",
    include("DirichletPrefixSums", "montgomery"),
    huge_pages
)]
pub fn dirichlet_convolution_and_prefix_sums(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(t);
    for _ in 0..t {
        sc!(n: BoundedInt<u64, 1_000_000_000_000>);
        let len = DirichletPrefixSums::<M>::quotients(n).count();
        sc!(f: [M; len], g: [M; len]);
        let f = DirichletPrefixSums::from_vec(n, f);
        let g = DirichletPrefixSums::from_vec(n, g);
        let h = f.dirichlet_convolve::<AddMulOperation<_>>(&g);
        pp!(@words h.as_slice());
    }
}
