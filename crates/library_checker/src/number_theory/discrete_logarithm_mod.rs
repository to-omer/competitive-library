use competitive::math::discrete_logarithm;
use competitive::prelude::*;

#[verify::library_checker("discrete_logarithm_mod", include("discrete_logarithm"))]
pub fn discrete_logarithm_mod(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(t, query: [(BoundedInt<u64, 999_999_999>, BoundedInt<u64, 999_999_999>, BoundedInt<u64, 1_000_000_000>); iter t]);
    for (x, y, m) in query {
        let ans = discrete_logarithm(x, y, m).map(|k| k as i64).unwrap_or(-1);
        pp!(ans);
    }
}
