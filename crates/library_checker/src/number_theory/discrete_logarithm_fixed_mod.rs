use competitive::math::PrimeDiscreteLogarithm;
use competitive::prelude::*;

#[verify::library_checker(
    "discrete_logarithm_fixed_mod",
    include("PrimeDiscreteLogarithm"),
    huge_pages
)]
pub fn discrete_logarithm_fixed_mod(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(p: u32, g: u32, n: usize, a: [BoundedInt<u32, 999_999_999>; n]);
    let dlog = PrimeDiscreteLogarithm::new(p, g, n);
    pp!(@lf @it dlog.log_batch(a));
}
