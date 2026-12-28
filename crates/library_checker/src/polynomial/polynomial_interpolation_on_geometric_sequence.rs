use competitive::prelude::*;
use competitive::{math::Fps998244353, num::montgomery::MInt998244353 as M};

#[verify::library_checker(
    "polynomial_interpolation_on_geometric_sequence",
    include("FormalPowerSeries"),
    huge_pages
)]
pub fn polynomial_interpolation_on_geometric_sequence(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, a: M, r: M, y: [M; n]);
    let f = Fps998244353::interpolate_geometric(a, r, y);
    pp!(@words f.data);
}
