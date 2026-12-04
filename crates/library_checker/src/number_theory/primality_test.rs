use competitive::math::is_prime;
use competitive::prelude::*;

#[verify::library_checker("primality_test", include("is_prime"))]
pub fn primality_test(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(q);
    for _ in 0..q {
        sc!(n: u64);
        let ans = if is_prime(n) { "Yes" } else { "No" };
        pp!(ans);
    }
}
