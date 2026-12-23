use competitive::prelude::*;
use competitive::{math::Fps998244353, num::montgomery::MInt998244353 as M};

#[verify::library_checker(
    "composition_of_formal_power_series_large",
    include("FormalPowerSeries"),
    huge_pages
)]
pub fn composition_of_formal_power_series_large(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, a: [M; n], b: [M; n]);
    let f = Fps998244353::from_vec(a);
    let g = Fps998244353::from_vec(b);
    pp!(@words f.compose(&g, n).data);
}
