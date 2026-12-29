use competitive::prelude::*;
use competitive::{math::Fps998244353, num::montgomery::MInt998244353 as M};

#[verify::library_checker("polynomial_root_finding", include("FormalPowerSeries"))]
pub fn polynomial_root_finding(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, f: [M; n + 1]);
    let roots = Fps998244353::from_vec(f).roots();
    pp!(roots.len(); @words roots);
}
