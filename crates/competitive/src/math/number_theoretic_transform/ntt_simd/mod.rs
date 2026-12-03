use super::*;
use std::arch::x86_64::*;

pub use kernel::{LAZY_THRESHOLD, finish_blocks};
use kernel::{add_scalar, mul_scalar, normalize_scalar, sub_scalar};

#[macro_use]
mod kernel;
mod convolution_avx2;
mod convolution_u64;
pub mod ntt_avx2;
pub mod ntt_avx512;

pub use convolution_avx2::{
    convolve_scaled_blocks, double_blocks_avx2, inverse_transform_blocks_avx2,
    multiply_blocks_avx2, reversion_product_avx2, transform_blocks_avx2,
};
pub use convolution_u64::convolve as convolve_u64_avx2;
