use competitive::math::DirichletPrefixSums;
use competitive::num::montgomery::MInt469762049 as M;
use competitive::prelude::*;

#[verify::library_checker(
    "sum_of_multiplicative_function_large",
    include("multiplicative_sum_linear", "montgomery")
)]
pub fn sum_of_multiplicative_function_large(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(t, cases: [(BoundedInt<u64, 10_000_000_000_000>, M, M); iter t]);
    for (n, a, b) in cases {
        let sum = DirichletPrefixSums::multiplicative_sum_linear(n, a, b, |p, e| {
            a * M::from(e) + b * M::from(p)
        });
        pp!(sum);
    }
}
