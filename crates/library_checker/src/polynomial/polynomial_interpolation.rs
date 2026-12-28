use competitive::prelude::*;
use competitive::{math::Fps998244353, num::montgomery::MInt998244353 as M};

#[verify::library_checker("polynomial_interpolation", include("FormalPowerSeries"), huge_pages)]
pub fn polynomial_interpolation(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, x: [M; n], y: [M; n]);
    let f = Fps998244353::interpolate(&x, &y);
    pp!(@words f.data);
}
