use competitive::prelude::*;
use competitive::{math::Fps998244353, num::montgomery::MInt998244353 as M};

#[verify::library_checker(
    "shift_of_sampling_points_of_polynomial",
    include("FormalPowerSeries"),
    huge_pages
)]
pub fn shift_of_sampling_points_of_polynomial(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, m, c: M, values: [M; n]);
    let result = Fps998244353::shift_of_sampling_points(&values, c, m);
    pp!(@words result);
}
