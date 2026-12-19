use competitive::prelude::*;
use competitive::{math::Fps998244353, num::montgomery::MInt998244353 as M};

#[verify::library_checker("polynomial_taylor_shift", include("FormalPowerSeries"), huge_pages)]
pub fn polynomial_taylor_shift(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, c: M, a: [M; n; capacity (n.saturating_sub(1) * 2).next_power_of_two()]);
    let a = Fps998244353::from_vec(a);
    let res = a.taylor_shift(c);
    pp!(@words res.data);
}
