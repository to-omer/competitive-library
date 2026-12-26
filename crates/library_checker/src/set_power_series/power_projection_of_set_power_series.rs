use competitive::prelude::*;
use competitive::{
    algebra::AddMulOperation, math::SubsetConvolve, num::mint_basic::MInt998244353 as M,
};

#[verify::library_checker(
    "power_projection_of_set_power_series",
    include("SubsetConvolve", "MInt"),
    huge_pages
)]
pub fn power_projection_of_set_power_series(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, m, a: [M; 1 << n], w: [M; 1 << n]);
    let c = SubsetConvolve::<AddMulOperation<_>>::power_projection(&a, w, m);
    pp!(@words c);
}
