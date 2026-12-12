use competitive::prelude::*;
use competitive::{
    algebra::AddMulOperation, math::SparseMatrix, num::mint_basic::MInt998244353 as M,
};

#[verify::library_checker("sparse_matrix_det", include("BlackBoxMatrix", "MInt"))]
pub fn sparse_matrix_det(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, k, abc: [(BoundedInt<usize, 2_999>, BoundedInt<usize, 2_999>, M); k]);
    let s = SparseMatrix::<AddMulOperation<_>>::from_nonzero((n, n), abc);
    let ans = s.determinant();
    pp!(ans);
}
