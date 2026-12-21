use competitive::math::min_of_mod_of_linear as min_of_mod_of_linear_library;
use competitive::prelude::*;

#[verify::library_checker("min_of_mod_of_linear", include("mod_linear"))]
pub fn min_of_mod_of_linear(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(t, query: [(BoundedInt<u64, 1_000_000_000>, BoundedInt<u64, 1_000_000_000>, BoundedInt<u64, 999_999_999>, BoundedInt<u64, 999_999_999>); iter t]);
    for (n, m, a, b) in query {
        pp!(min_of_mod_of_linear_library(n, a, b, m));
    }
}
