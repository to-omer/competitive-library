use competitive::prelude::*;
use competitive::{algebra::AddMulOperation, math::Matrix, num::mint_basic::MInt998244353 as M};

#[verify::library_checker("adjugate_matrix", include("Matrix", "MInt"))]
pub fn adjugate_matrix(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, a: [[M; n]; n]);
    let a = Matrix::<AddMulOperation<_>>::from_vec(a);
    pp!(@it2d a.adjugate().data);
}
