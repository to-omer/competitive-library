use competitive::math::Fps998244353;
use competitive::prelude::*;

#[verify::library_checker(
    "stirling_number_of_the_second_kind",
    include("FormalPowerSeries"),
    huge_pages
)]
pub fn stirling_number_of_the_second_kind(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n);
    let f = Fps998244353::stirling_second(n);
    pp!(@words f.data);
}
