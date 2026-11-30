use competitive::prelude::*;
use competitive::{algebra::AddMulOperation, math::Matrix, num::mint_basic::MInt998244353 as M};

#[verify::library_checker("characteristic_polynomial", include("Matrix", "MInt"))]
pub fn characteristic_polynomial(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, a: [[M; n]; n]);
    let p = Matrix::<AddMulOperation<_>>::from_vec(a).characteristic_polynomial();
    pp!(@words p);
}
