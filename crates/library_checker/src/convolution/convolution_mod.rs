use competitive::prelude::*;
use competitive::{
    math::{Convolve998244353, RelaxedConvolution},
    num::{Zero, montgomery::MInt998244353 as M},
};

#[verify::library_checker("convolution_mod", include("NumberTheoreticTransform"), huge_pages)]
pub fn convolution_mod(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, m);
    let size = (n + m).saturating_sub(1).max(1).next_power_of_two();
    sc!(a: [u32; n; capacity size], b: [u32; m; capacity size]);
    let c = Convolve998244353::convolve_u32(a, b);
    pp!(@words c);
}

#[verify::library_checker(
    "convolution_mod",
    include("RelaxedConvolution", "NumberTheoreticTransform"),
    huge_pages
)]
pub fn convolution_mod_online(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, m, a: [M; n], b: [M; iter m]);
    let a = a.into_iter().chain(std::iter::repeat(M::zero()));
    let b = b.chain(std::iter::repeat(M::zero()));
    let mut c = RelaxedConvolution::<M, Convolve998244353>::default();
    pp!(@it a.zip(b).take(n + m - 1).map(|(x, y)| c.push(x, y)));
}
