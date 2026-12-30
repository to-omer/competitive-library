//! mathematical datas

use crate::algebra::{
    AbelianGroup, AddMulOperation, AdditiveOperation, ArrayOperation, Associative, DotProduct,
    ExpBits, Field, Group, Invertible, Magma, Monoid, ProductSum, Ring, SemiRing, Unital,
};
use crate::algorithm::{SbtNode, rational_binary_search, smawk};
use crate::array;
use crate::data_structure::{BitSet, BitVector};
#[cfg(target_arch = "x86_64")]
use crate::num::montgomery_simd;
use crate::num::{
    BarrettReduction, Complex, ExtendedGcd, IntBase, MInt, MIntBase, MIntConvert, MIntDotProduct,
    One, RangeBoundsExt, Signed, URational, Unsigned, Wrapping, Zero, montgomery,
};
use crate::tools::{SerdeByteStr, Xorshift, advise_huge_pages};
#[cfg(target_arch = "x86_64")]
use crate::tools::{SimdBackend, avx512_supported, simd_backend};

#[codesnip::entry("ArbitraryModBinomial")]
pub use self::arbitrary_mod_binomial::ArbitraryModBinomial;
#[codesnip::entry("ArrayMatrix")]
pub use self::array_matrix::ArrayMatrix;
#[codesnip::entry("ArrayVec")]
pub use self::array_vec::{ArrayVec, ToArrayVec, ToArrayVecScalar};
#[codesnip::entry("band_matrix")]
pub use self::band_matrix::{solve_banded_system, solve_tridiagonal_system};
#[codesnip::entry("BinomialPrefixSum")]
pub use self::binomial_prefix_sum::{BinomialPolynomialPrefixSum, BinomialPrefixSum};
#[codesnip::entry("BitMatrix")]
pub use self::bit_matrix::{BitMatrix, BitMatrixSolution};
#[codesnip::entry("bitwise_transform")]
pub use self::bitwise_transform::bitwise_transform;
#[codesnip::entry("BitwiseandConvolve")]
pub use self::bitwiseand_convolve::{
    BitwiseandConvolve, OnlineSupersetMobiusTransform, OnlineSupersetZetaTransform,
};
#[codesnip::entry("BitwiseorConvolve")]
pub use self::bitwiseor_convolve::{
    BitwiseorConvolve, OnlineBitwiseorConvolve, OnlineSubsetMobiusTransform,
    OnlineSubsetZetaTransform,
};
#[codesnip::entry("BitwisexorConvolve")]
pub use self::bitwisexor_convolve::BitwisexorConvolve;
#[codesnip::entry("BlackBoxMatrix")]
pub use self::black_box_matrix::{BlackBoxMatrix, BlackBoxMatrixImpl, SparseMatrix};
#[codesnip::entry("BlackBoxMIntMatrix")]
pub use self::black_box_mint_matrix::BlackBoxMIntMatrix;
#[codesnip::entry("carmichael_lambda")]
pub use self::carmichael_lambda::{
    carmichael_lambda, is_primitive_root, mod_tetration, multiplicative_order,
};
#[codesnip::entry("ConvolveSteps")]
pub use self::convolve_steps::ConvolveSteps;
#[codesnip::entry("count_primes")]
pub use self::count_primes::count_primes;
#[codesnip::entry("count_squarefrees")]
pub use self::count_squarefrees::count_squarefrees;
#[codesnip::entry("DirichletPrefixSums")]
pub use self::dirichlet_prefix_sums::DirichletPrefixSums;
#[codesnip::entry("discrete_logarithm")]
pub use self::discrete_logarithm::{discrete_logarithm, discrete_logarithm_prime_mod};
#[codesnip::entry("divisor_count_sum")]
pub use self::divisor_count_sum::divisor_count_sum;
#[codesnip::entry("egf_product")]
pub use self::egf_product::egf_product;
#[codesnip::entry("euler_phi_sum")]
pub use self::euler_phi_sum::euler_phi_sum;
#[codesnip::entry("factorial")]
pub use self::factorial::MemorizedFactorial;
#[codesnip::entry("FareySequence")]
pub use self::farey_sequence::FareySequence;
#[codesnip::entry("fast_fourier_transform")]
pub use self::fast_fourier_transform::ConvolveRealFft;
#[codesnip::entry("FastPrimeMod")]
pub use self::fast_prime_mod::FastPrimeMod;
#[codesnip::entry("FloorMoments")]
pub use self::floor_moments::{FloorMoments, PolygonBoundary};
#[codesnip::entry("floor_sum")]
pub use self::floor_sum::{
    floor_monoid_product, floor_power_sum, floor_sum, floor_sum_i64, floor_sum_polynomial,
    floor_sum_polynomial_i64, floor_sum_polynomial_weighted, floor_sum_range_freq,
};
#[codesnip::entry("FormalPowerSeries")]
pub use self::formal_power_series::{
    FormalPowerSeries, FormalPowerSeriesCoefficient, FormalPowerSeriesCoefficientSqrt, Fps,
    Fps998244353,
};
#[codesnip::entry("garner")]
pub use self::garner::Garner;
pub use self::gcd::*;
#[codesnip::entry("GcdConvolve")]
pub use self::gcd_convolve::GcdConvolve;
#[codesnip::entry("highly_composite_number")]
pub use self::highly_composite_number::highly_composite_number;
#[codesnip::entry("Karatsuba")]
pub use self::karatsuba::Karatsuba;
#[codesnip::entry("kth_root")]
pub use self::kth_root::kth_root;
#[codesnip::entry("lagrange_interpolation")]
pub use self::lagrange_interpolation::lagrange_interpolation;
#[codesnip::entry("LcmConvolve")]
pub use self::lcm_convolve::LcmConvolve;
#[codesnip::entry("linear_congruence")]
pub use self::linear_congruence::{solve_linear_congruence, solve_simultaneous_linear_congruence};
#[codesnip::entry("linear_diophantine")]
pub use self::linear_diophantine::solve_linear_diophantine;
#[codesnip::entry("Matrix")]
pub use self::matrix::Matrix;
#[codesnip::entry("min_plus_convolution")]
pub use self::min_plus_convolution::*;
#[codesnip::entry("MIntMatrix")]
pub use self::mint_matrix::MIntMatrix;
#[codesnip::entry("mod_kth_root")]
pub use self::mod_kth_root::mod_kth_root;
#[codesnip::entry("mod_linear")]
pub use self::mod_linear::{
    first_mod_range_of_linear, max_of_mod_of_linear_segments, min_of_mod_of_linear,
    min_of_mod_of_linear_segments,
};
#[codesnip::entry("mod_pow")]
pub use self::mod_pow::mod_pow;
#[codesnip::entry("mod_sqrt_batch")]
pub use self::mod_sqrt_batch::mod_sqrt_batch;
#[codesnip::entry("NumberTheoreticTransform")]
pub use self::number_theoretic_transform::{
    Convolve, Convolve998244353, MIntConvolve, NttReuse, U64Convolve,
};
#[codesnip::entry("PowPrec")]
pub use self::pow_prec::PowPrec;
#[codesnip::entry("is_prime")]
pub use self::primality::is_prime;
#[codesnip::entry("PrimeDiscreteLogarithm")]
pub use self::prime_discrete_logarithm::PrimeDiscreteLogarithm;
#[codesnip::entry("prime_factors")]
pub use self::prime_factors::{
    divisors, euler_phi, moebius, prime_factors, prime_factors_flatten, prime_factors_flatten_batch,
};
#[codesnip::entry("PrimeList")]
pub use self::prime_list::{PrimeList, with_prime_list};
#[codesnip::entry("PrimeTable")]
pub use self::prime_table::PrimeTable;
#[codesnip::entry("primitive_pythagorean_triples")]
pub use self::primitive_pythagorean_triples::primitive_pythagorean_triples;
#[codesnip::entry("primitive_root")]
pub use self::primitive_root::{primitive_root, primitive_roots};
#[codesnip::entry("RelaxedConvolution")]
pub use self::relaxed_convolution::RelaxedConvolution;
#[codesnip::entry("SubsetConvolve")]
pub use self::subset_convolve::SubsetConvolve;
#[codesnip::entry("sum_of_exponential_times_polynomial")]
pub use self::sum_of_exponential_times_polynomial::{
    sum_of_exponential_times_polynomial, sum_of_exponential_times_polynomial_limit,
};
#[codesnip::entry("SymmetricGroupConvolve")]
pub use self::symmetric_group_convolve::SymmetricGroupConvolve;
#[codesnip::entry("two_square_sum")]
pub use self::two_square_sum::{two_square_sum, two_square_sum_batch};

#[codesnip::entry(
    "ArbitraryModBinomial",
    include("BarrettReduction", "integer", "prime_factors", "primitive_root")
)]
mod arbitrary_mod_binomial;
#[codesnip::entry("ArrayMatrix", include("ring", "avx_helper"))]
mod array_matrix;
#[codesnip::entry("ArrayVec")]
mod array_vec;
#[codesnip::entry("band_matrix", include("ring"))]
mod band_matrix;
#[codesnip::entry("BinomialPrefixSum", include("factorial", "MIntDotProduct"))]
mod binomial_prefix_sum;
#[codesnip::entry("BitMatrix", include("BitSet", "avx_helper"))]
mod bit_matrix;
#[cfg(target_arch = "x86_64")]
#[codesnip::entry("_bitwise_simd", include("ring", "montgomery_simd"))]
pub mod bitwise_simd;
#[codesnip::entry("bitwise_transform")]
mod bitwise_transform;
#[codesnip::entry("BitwiseandConvolve", include("_zeta_transform", "_bitwise_simd"))]
mod bitwiseand_convolve;
#[codesnip::entry(
    "BitwiseorConvolve",
    include("_zeta_transform", "bitwise_transform", "_bitwise_simd")
)]
mod bitwiseor_convolve;
#[codesnip::entry("BitwisexorConvolve", include("_zeta_transform", "_bitwise_simd"))]
mod bitwisexor_convolve;
#[codesnip::entry("BlackBoxMatrix", include("Matrix"))]
mod black_box_matrix;
#[codesnip::entry(
    "BlackBoxMIntMatrix",
    include("BlackBoxMatrix", "FormalPowerSeries", "MIntDotProduct", "Xorshift")
)]
mod black_box_mint_matrix;
#[codesnip::entry(
    "carmichael_lambda",
    include("prime_factors", "lcm", "PrimeList", "mod_pow")
)]
mod carmichael_lambda;
#[codesnip::entry("ConvolveSteps")]
mod convolve_steps;
#[codesnip::entry("count_primes", include("PrimeList"))]
mod count_primes;
#[codesnip::entry("count_squarefrees", include("PrimeList"))]
mod count_squarefrees;
#[codesnip::entry("DirichletPrefixSums", include("ring", "PrimeList", "_huge_pages"))]
mod dirichlet_prefix_sums;
#[codesnip::entry(
    "discrete_logarithm",
    include(
        "BarrettReduction",
        "linear_congruence",
        "primitive_root",
        "PrimeList",
        "Xorshift",
        "avx_helper",
        "montgomery_simd"
    )
)]
mod discrete_logarithm;
#[codesnip::entry(
    "division_free_xor_convolution",
    include("SubsetConvolve", "BitwiseandConvolve")
)]
mod division_free_xor_convolution;
#[codesnip::entry("divisor_count_sum")]
mod divisor_count_sum;
#[codesnip::entry(
    "egf_product",
    include("NumberTheoreticTransform", "modinv", "factorial")
)]
mod egf_product;
#[codesnip::entry("euler_phi_sum", include("PrimeList"))]
mod euler_phi_sum;
#[codesnip::entry("factorial", include("MIntBase", "avx_helper", "montgomery_simd"))]
mod factorial;
#[codesnip::entry("FareySequence", include("DirichletPrefixSums", "stern_brocot_tree"))]
mod farey_sequence;
#[codesnip::entry(
    "fast_fourier_transform",
    include(
        "Complex",
        "_partial_fft",
        "NumberTheoreticTransform",
        "avx_helper",
        "_huge_pages"
    )
)]
mod fast_fourier_transform;
#[codesnip::entry("FastPrimeMod", include("is_prime", "primitive_root", "Xorshift"))]
mod fast_prime_mod;
#[codesnip::entry(
    "FloorMoments",
    include("FormalPowerSeries", "MIntDotProduct", "floor_sum")
)]
mod floor_moments;
#[codesnip::entry("floor_sum", include("algebra", "ring", "integer", "BarrettReduction"))]
mod floor_sum;
#[codesnip::entry(
    "FormalPowerSeries",
    include(
        "Karatsuba",
        "NumberTheoreticTransform",
        "montgomery",
        "mod_sqrt",
        "factorial",
        "gcd",
        "Xorshift"
    )
)]
mod formal_power_series;
#[codesnip::entry(include("integer"))]
mod garner;
#[codesnip::entry("gaussian_gcd", include("Complex"))]
mod gaussian_gcd;
mod gcd;
#[codesnip::entry("GcdConvolve", include("_zeta_transform", "PrimeList"))]
mod gcd_convolve;
#[codesnip::entry("hafnian", include("Matrix", "_huge_pages", "avx_helper"))]
mod hafnian;
#[codesnip::entry("highly_composite_number")]
mod highly_composite_number;
#[codesnip::entry("Karatsuba", include("zero_one"))]
mod karatsuba;
#[codesnip::entry("kth_root")]
mod kth_root;
#[codesnip::entry("lagrange_interpolation", include("factorial", "MIntBase"))]
mod lagrange_interpolation;
#[codesnip::entry("LcmConvolve", include("_zeta_transform", "PrimeList"))]
mod lcm_convolve;
#[codesnip::entry(include("integer"))]
mod linear_congruence;
#[codesnip::entry(include("integer", "discrete_steps"))]
mod linear_diophantine;
#[codesnip::entry("Matrix", include("zero_one", "ring", "_huge_pages", "avx_helper"))]
mod matrix;
#[codesnip::entry(
    "min_plus_convolution",
    include("integer", "NumberTheoreticTransform", "smawk")
)]
mod min_plus_convolution;
#[cfg(target_arch = "x86_64")]
#[codesnip::entry("NumberTheoreticTransform")]
mod mint_fft_convolve;
#[codesnip::entry(
    "MIntMatrix",
    include("Matrix", "MIntDotProduct", "factorial", "Xorshift")
)]
mod mint_matrix;
#[codesnip::entry("mod_kth_root", include("integer", "is_prime"))]
mod mod_kth_root;
#[codesnip::entry("mod_linear")]
mod mod_linear;
#[codesnip::entry("mod_pow", include("BarrettReduction"))]
mod mod_pow;
#[codesnip::entry("mod_sqrt", include("MIntBase"))]
mod mod_sqrt;
#[codesnip::entry("mod_sqrt_batch", include("mod_pow"))]
mod mod_sqrt_batch;
#[codesnip::entry("is_prime")]
mod montgomery_reduction64;
#[codesnip::entry(
    "multiplicative_sum_linear",
    include(
        "DirichletPrefixSums",
        "MIntDotProduct",
        "ArrayOperation",
        "_huge_pages"
    )
)]
mod multiplicative_sum;
#[codesnip::entry(
    "NumberTheoreticTransform",
    include(
        "MInt",
        "montgomery",
        "montgomery_simd",
        "ConvolveSteps",
        "avx_helper",
        "_partial_fft",
        "_huge_pages"
    )
)]
mod number_theoretic_transform;
#[codesnip::entry("_partial_fft", include("Complex"))]
pub mod partial_fft;
#[codesnip::entry("PowPrec", include("MIntBase", "prime_factors"))]
mod pow_prec;
#[codesnip::entry("is_prime")]
mod primality;
#[codesnip::entry(
    "PrimeDiscreteLogarithm",
    include(
        "_huge_pages",
        "discrete_logarithm",
        "integer",
        "is_prime",
        "mod_pow",
        "montgomery_simd",
        "PrimeList"
    )
)]
mod prime_discrete_logarithm;
#[codesnip::entry("prime_factors", include("is_prime", "gcd", "Xorshift"))]
mod prime_factors;
#[codesnip::entry("PrimeList", include("BitVector"))]
mod prime_list;
#[codesnip::entry("prime_residue_sums", include("DirichletPrefixSums", "ArrayOperation"))]
mod prime_residue_sums;
#[codesnip::entry("PrimeTable", include("zero_one"))]
mod prime_table;
#[codesnip::entry("primitive_pythagorean_triples", include("gcd"))]
mod primitive_pythagorean_triples;
#[codesnip::entry("primitive_root", include("is_prime", "prime_factors"))]
mod primitive_root;
#[codesnip::entry("RelaxedConvolution", include("ConvolveSteps", "zero_one"))]
mod relaxed_convolution;
#[codesnip::entry(
    "SubsetConvolve",
    include("BitwisexorConvolve", "_huge_pages", "avx_helper")
)]
mod subset_convolve;
#[codesnip::entry("sum_of_exponential_times_polynomial", include("MIntBase"))]
mod sum_of_exponential_times_polynomial;
#[codesnip::entry("SymmetricGroupConvolve", include("ConvolveSteps", "Matrix"))]
mod symmetric_group_convolve;
#[codesnip::entry("two_square_sum", include("Complex", "prime_factors", "mod_pow"))]
mod two_square_sum;

#[codesnip::entry("_zeta_transform", include("algebra", "ring", "ConvolveSteps"))]
#[codesnip::skip]
#[allow(dead_code)]
#[doc(hidden)]
enum ZetaTransformSnippets {}

#[codesnip::entry(when("Matrix", "coding"))]
impl<R> SerdeByteStr for Matrix<R>
where
    R: SemiRing<T: SerdeByteStr>,
{
    fn serialize(&self, buf: &mut Vec<u8>) {
        self.data.serialize(buf);
    }

    fn deserialize<I>(iter: &mut I) -> Self
    where
        I: Iterator<Item = u8>,
    {
        Self::from_vec(Vec::deserialize(iter))
    }
}
