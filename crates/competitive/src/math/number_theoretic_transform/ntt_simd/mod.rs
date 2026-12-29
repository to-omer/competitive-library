use super::*;
use std::arch::x86_64::*;

pub use kernel::finish_blocks;
use kernel::{add_scalar, normalize_scalar, sub_scalar};

#[macro_use]
mod kernel;
#[allow(unsafe_op_in_unsafe_fn)] // The block kernels traverse transform buffers with raw pointers.
mod convolution_avx2;
mod convolution_u64;
pub mod ntt_avx2;
pub mod ntt_avx512;

pub use convolution_avx2::{
    apply_chirp_avx2, convolve_scaled_blocks, double_blocks_avx2, geometric_avx2,
    halve_blocks_avx2, inverse_pair_avx2, inverse_transform_blocks_avx2, inverse_window_avx2,
    multiply_blocks_avx2, multiply_pairs_avx2, reconstruct_mint_avx2, reversion_product_avx2,
    substitution_avx2, transform_blocks_avx2, transform_lanes_avx2,
};
pub use convolution_u64::convolve as convolve_u64_avx2;
