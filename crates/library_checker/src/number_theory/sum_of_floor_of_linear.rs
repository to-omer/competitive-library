use competitive::math::floor_sum;
use competitive::prelude::*;

#[verify::library_checker("sum_of_floor_of_linear", include("floor_sum"))]
pub fn sum_of_floor_of_linear(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(t, query: [(BoundedInt<u64, 1_000_000_000>, BoundedInt<u64, 1_000_000_000>, BoundedInt<u64, 999_999_999>, BoundedInt<u64, 999_999_999>); iter t]);
    for (n, m, a, b) in query {
        pp!(floor_sum(n, a, b, m));
    }
}
