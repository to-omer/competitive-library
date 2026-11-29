use competitive::prelude::*;
use competitive::{math::Fps998244353, num::montgomery::MInt998244353 as M};

#[verify::library_checker(
    "compositional_inverse_of_formal_power_series_large",
    include("FormalPowerSeries")
)]
pub fn compositional_inverse_of_formal_power_series_large(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, a: [M; n; capacity n]);
    let f = Fps998244353::from_vec(a);
    let g = f.compositional_inverse(n);
    let values: Vec<_> = g.data.into_iter().map(M::inner).collect();
    pp!(@sparse_u32 values);
}
