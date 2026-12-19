use competitive::prelude::*;
use competitive::{math::Fps998244353, num::montgomery::MInt998244353 as M};

#[verify::library_checker(
    "product_of_polynomial_sequence",
    include("FormalPowerSeries"),
    huge_pages
)]
pub fn product_of_polynomial_sequence(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n);
    let mut data = Vec::with_capacity(n);
    let mut offsets = Vec::with_capacity(n + 1);
    offsets.push(0);
    for _ in 0..n {
        sc!(d, a: [M; iter d + 1]);
        data.extend(a);
        offsets.push(data.len());
    }
    let polys = offsets.windows(2).map(|w| data[w[0]..w[1]].iter().copied());
    let f = Fps998244353::product_all(polys, usize::MAX);
    pp!(@words f.data);
}
