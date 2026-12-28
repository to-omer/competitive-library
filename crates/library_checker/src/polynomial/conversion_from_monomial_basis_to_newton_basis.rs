use competitive::prelude::*;
use competitive::{math::Fps998244353, num::montgomery::MInt998244353 as M};

#[verify::library_checker(
    "conversion_from_monomial_basis_to_newton_basis",
    include("FormalPowerSeries"),
    huge_pages
)]
pub fn conversion_from_monomial_basis_to_newton_basis(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, a: [M; n], p: [M; n]);
    let result = Fps998244353::from_vec(a).into_newton_basis(&p);
    pp!(@words result);
}
