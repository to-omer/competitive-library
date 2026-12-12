use competitive::prelude::*;
use competitive::{math::Fps, num::mint_basic::MInt998244353 as M};

#[verify::library_checker(
    "pow_of_formal_power_series_sparse",
    include("FormalPowerSeries"),
    huge_pages
)]
pub fn pow_of_formal_power_series_sparse(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, k, m, terms: [(BoundedInt<usize, 999_999>, M); k]);
    let mut f = Fps::zeros(terms.last().map_or(1, |&(i, _)| i + 1));
    for (i, a) in terms {
        f[i] = a;
    }
    let g = f.pow(m, n);
    pp!(@words g.data);
}
