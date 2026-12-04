use competitive::prelude::*;
use competitive::{math::Fps998244353, num::montgomery::MInt998244353 as M};

#[verify::library_checker("log_of_formal_power_series", include("FormalPowerSeries"), huge_pages)]
pub fn log_of_formal_power_series(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, a: [M; n]);
    let f = Fps998244353::from_vec(a);
    let g = f.log(n);
    pp!(@words g.data);
}
