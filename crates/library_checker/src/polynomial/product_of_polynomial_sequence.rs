use competitive::prelude::*;
use competitive::{math::Fps998244353, num::montgomery::MInt998244353 as M};

#[verify::library_checker(
    "product_of_polynomial_sequence",
    include("FormalPowerSeries"),
    huge_pages
)]
pub fn product_of_polynomial_sequence(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, mut data: [u32; 2 * n]);
    let (mut rows, mut end) = (n, 0);
    loop {
        while end < data.len() {
            end += data[end] as usize + 2;
            rows -= 1;
        }
        // Each unread row has at least a degree and a coefficient, so these tokens always exist.
        let count = end - data.len() + 2 * rows;
        if count == 0 {
            break;
        }
        sc!(tail: [u32; count]);
        data.extend(tail);
    }
    let mut rest = data.as_slice();
    let polys = std::iter::from_fn(|| {
        let (&d, tail) = rest.split_first()?;
        let (row, tail) = tail.split_at(d as usize + 1);
        rest = tail;
        Some(row.iter().map(|&a| M::from(a)))
    });
    let f = Fps998244353::product_all(polys, usize::MAX);
    pp!(@words f.data);
}
