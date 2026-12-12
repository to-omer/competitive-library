use competitive::num::mint_basic::DynMIntU32;
use competitive::{math::MemorizedFactorial, prelude::*};

#[verify::library_checker("binomial_coefficient_prime_mod", include("factorial", "MInt"))]
pub fn binomial_coefficient_prime_mod(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(t, m: u32, nk: [(BoundedInt<usize, 9_999_999>, BoundedInt<usize, 9_999_999>); t]);
    DynMIntU32::set_mod(m);
    let max_n = nk.iter().map(|(n, _)| n).max().cloned().unwrap_or_default();
    let f = MemorizedFactorial::new(max_n);
    for (n, k) in nk {
        let ans: DynMIntU32 = f.combination(n, k);
        pp!(ans);
    }
}
