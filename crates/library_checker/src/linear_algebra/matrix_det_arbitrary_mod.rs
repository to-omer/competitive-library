use competitive::prelude::*;
use competitive::{
    algebra::AddMulOperation,
    math::{MIntMatrix, Matrix},
    num::mint_basic::DynMIntU32 as M,
};

#[verify::library_checker("matrix_det_arbitrary_mod", include("MIntMatrix", "MInt"))]
pub fn matrix_det_arbitrary_mod(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, m: u32);
    M::set_mod(m);
    sc!(a: [[M; n]; n]);
    let mut a = Matrix::<AddMulOperation<_>>::from_vec(a);
    pp!(a.determinant_arbitrary_mod());
}
