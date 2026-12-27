use competitive::prelude::*;
use competitive::{
    math::{Convolve998244353, Fps998244353, RelaxedConvolution},
    num::montgomery::MInt998244353 as M,
};

#[verify::library_checker("inv_of_formal_power_series", include("FormalPowerSeries"), huge_pages)]
pub fn inv_of_formal_power_series(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, a: [M; n]);
    let f = Fps998244353::from_vec(a);
    let g = f.inv(n);
    pp!(@words g.data);
}

#[verify::library_checker(
    "inv_of_formal_power_series",
    include("RelaxedConvolution", "NumberTheoreticTransform"),
    huge_pages
)]
pub fn inv_of_formal_power_series_online(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, a: [M; iter n]);
    let inv = RelaxedConvolution::<M, Convolve998244353>::inv();
    pp!(@it a.map(inv));
}
