use competitive::prelude::*;
use competitive::{
    math::{Convolve998244353, Fps998244353, RelaxedConvolution},
    num::montgomery::MInt998244353 as M,
};

#[verify::library_checker("pow_of_formal_power_series", include("FormalPowerSeries"), huge_pages)]
pub fn pow_of_formal_power_series(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, m, a: [M; n]);
    let f = Fps998244353::from_vec(a);
    let g = f.pow(m, n);
    pp!(@words g.data);
}

#[verify::library_checker(
    "pow_of_formal_power_series",
    include("RelaxedConvolution", "NumberTheoreticTransform"),
    huge_pages
)]
pub fn pow_of_formal_power_series_online(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, m, a: [M; iter n]);
    let pow = RelaxedConvolution::<M, Convolve998244353>::pow(m);
    pp!(@it a.map(pow));
}
