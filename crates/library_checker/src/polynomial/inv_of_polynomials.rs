use competitive::prelude::*;
use competitive::{math::Fps998244353, num::montgomery::MInt998244353 as M};

#[verify::library_checker("inv_of_polynomials", include("FormalPowerSeries"), huge_pages)]
pub fn inv_of_polynomials(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, m, f: [M; n], g: [M; m]);
    let f = Fps998244353::from_vec(f);
    let g = Fps998244353::from_vec(g);
    if let Some(h) = f.inv_mod(g) {
        pp!(h.length(); @words h.data);
    } else {
        pp!(-1);
    }
}
