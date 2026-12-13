use competitive::math::Convolve998244353;
use competitive::prelude::*;

#[verify::library_checker("convolution_mod", include("NumberTheoreticTransform"), huge_pages)]
pub fn convolution_mod(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, m);
    let size = (n + m).saturating_sub(1).max(1).next_power_of_two();
    sc!(a: [u32; n; capacity size], b: [u32; m; capacity size]);
    let c = Convolve998244353::convolve_u32(a, b);
    pp!(@words c);
}
