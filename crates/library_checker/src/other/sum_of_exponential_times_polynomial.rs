use competitive::math::sum_of_exponential_times_polynomial as sum_of_exponential_times_polynomial_library;
use competitive::{num::montgomery::MInt998244353 as M, prelude::*};

#[verify::library_checker(
    "sum_of_exponential_times_polynomial",
    include("sum_of_exponential_times_polynomial", "montgomery")
)]
pub fn sum_of_exponential_times_polynomial(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(r: M, d, n);
    pp!(sum_of_exponential_times_polynomial_library(r, d, n));
}
