use competitive::prelude::*;
use competitive::{algebra::AddMulOperation, math::Matrix, num::mint_basic::MInt998244353 as M};

#[verify::library_checker("pfaffian_of_matrix", include("Matrix", "MInt"))]
pub fn pfaffian_of_matrix(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, a: [[M; 2 * n]; 2 * n]);
    let mut a = Matrix::<AddMulOperation<_>>::from_vec(a);
    pp!(a.pfaffian());
}
