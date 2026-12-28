use competitive::math::sum_of_exponential_times_polynomial_limit as sum_of_exponential_times_polynomial_limit_library;
use competitive::{num::montgomery::MInt998244353 as M, prelude::*};

#[verify::library_checker(
    "sum_of_exponential_times_polynomial_limit",
    include("sum_of_exponential_times_polynomial", "montgomery"),
    huge_pages
)]
pub fn sum_of_exponential_times_polynomial_limit(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(r: M, d);
    pp!(sum_of_exponential_times_polynomial_limit_library(r, d));
}
