use competitive::prelude::*;
use competitive::{
    algebra::AddMulOperation, math::SubsetConvolve, num::mint_basic::MInt998244353 as M,
};

#[verify::library_checker(
    "polynomial_composite_set_power_series",
    include("SubsetConvolve", "MInt"),
    huge_pages
)]
pub fn polynomial_composite_set_power_series(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(m, n, f: [M; m], a: [M; 1 << n]);
    let c = SubsetConvolve::<AddMulOperation<_>>::compose(&f, &a);
    pp!(@words c);
}
