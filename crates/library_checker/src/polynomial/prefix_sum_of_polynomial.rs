use competitive::prelude::*;
use competitive::{math::Fps998244353, num::montgomery::MInt998244353 as M};

#[verify::library_checker("prefix_sum_of_polynomial", include("FormalPowerSeries"), huge_pages)]
pub fn prefix_sum_of_polynomial(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, a: [M; n]);
    let g = Fps998244353::from_vec(a).polynomial_prefix_sum();
    pp!(@words g.data);
}
