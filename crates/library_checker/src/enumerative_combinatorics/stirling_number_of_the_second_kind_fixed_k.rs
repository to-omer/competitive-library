use competitive::math::Fps998244353;
use competitive::prelude::*;

#[verify::library_checker(
    "stirling_number_of_the_second_kind_fixed_k",
    include("FormalPowerSeries"),
    huge_pages
)]
pub fn stirling_number_of_the_second_kind_fixed_k(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, k);
    let f = Fps998244353::stirling_second_fixed_k(n, k);
    pp!(@words f.data);
}
