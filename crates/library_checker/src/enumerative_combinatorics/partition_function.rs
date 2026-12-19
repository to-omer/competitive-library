use competitive::math::Fps998244353;
use competitive::prelude::*;

#[verify::library_checker("partition_function", include("FormalPowerSeries"), huge_pages)]
pub fn partition_function(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n);
    let f = Fps998244353::partition_numbers(n);
    pp!(@words f.data);
}
