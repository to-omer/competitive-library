use competitive::prelude::*;
use competitive::{math::Fps, num::mint_basic::MInt998244353 as M};

#[verify::library_checker(
    "sqrt_of_formal_power_series_sparse",
    include("FormalPowerSeries"),
    huge_pages
)]
pub fn sqrt_of_formal_power_series_sparse(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, k, terms: [(usize, M); k]);
    let mut f = Fps::zeros(terms.last().map_or(1, |&(i, _)| i + 1));
    for (i, a) in terms {
        f[i] = a;
    }
    if let Some(g) = f.sqrt(n) {
        let values: Vec<_> = g.data.into_iter().map(M::inner).collect();
        pp!(@sparse_u32 values);
    } else {
        pp!("-1");
    }
}
