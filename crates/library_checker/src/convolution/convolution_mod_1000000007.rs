use competitive::prelude::*;
use competitive::{
    math::{ConvolveSteps, MIntConvolve, RelaxedConvolution},
    num::{
        Zero,
        mint_basic::{MInt1000000007, Modulo1000000007},
    },
};

#[verify::library_checker(
    "convolution_mod_1000000007",
    include("NumberTheoreticTransform"),
    huge_pages
)]
pub fn convolution_mod_1000000007(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    type M = MInt1000000007;
    sc!(n, m, a: [M; n], b: [M; m]);
    let c = MIntConvolve::<Modulo1000000007>::convolve(a, b);
    pp!(@words c);
}

#[verify::library_checker(
    "convolution_mod_1000000007",
    include("RelaxedConvolution", "NumberTheoreticTransform"),
    huge_pages
)]
pub fn convolution_mod_1000000007_online(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    type M = MInt1000000007;
    sc!(n, m, a: [M; n], b: [M; iter m]);
    let product = RelaxedConvolution::<_, MIntConvolve<Modulo1000000007>>::with_fixed_factor(&a);
    pp!(@it b.chain(std::iter::repeat_n(M::zero(), n - 1)).map(product));
}
