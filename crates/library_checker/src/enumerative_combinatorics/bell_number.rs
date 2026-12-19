use competitive::math::Fps998244353;
use competitive::prelude::*;

#[verify::library_checker("bell_number", include("FormalPowerSeries"), huge_pages)]
pub fn bell_number(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n);
    let f = Fps998244353::bell_numbers(n);
    pp!(@words f.data);
}
