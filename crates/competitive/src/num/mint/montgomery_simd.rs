pub use avx2::*;
pub use avx512::*;

/// Scalar Montgomery arithmetic for odd moduli below 2^31.
#[derive(Clone, Copy)]
pub struct Montgomery {
    pub modulus: u32,
    pub neg_inverse: u32,
}

impl Montgomery {
    pub fn new(modulus: u32) -> Self {
        let mut inverse = modulus;
        for _ in 0..5 {
            inverse = inverse.wrapping_mul(2u32.wrapping_sub(inverse.wrapping_mul(modulus)));
        }
        Self {
            modulus,
            neg_inverse: inverse.wrapping_neg(),
        }
    }

    pub fn encode(self, residue: usize) -> u32 {
        (((residue as u64) << 32) % u64::from(self.modulus)) as u32
    }

    pub fn add(self, a: u32, b: u32) -> u32 {
        let v = a + b;
        v.min(v.wrapping_sub(self.modulus))
    }

    #[inline(always)]
    pub fn multiply(self, a: u32, b: u32) -> u32 {
        let product = u64::from(a) * u64::from(b);
        let correction = (product as u32).wrapping_mul(self.neg_inverse);
        let high = ((product + u64::from(correction) * u64::from(self.modulus)) >> 32) as u32;
        high.min(high.wrapping_sub(self.modulus))
    }
}

/// # Safety
/// Both pointers must cover an 8 by 8 tile at the specified row strides.
#[inline]
#[target_feature(enable = "avx2")]
pub unsafe fn transpose_eight(
    src: *const u32,
    src_stride: usize,
    dst: *mut u32,
    dst_stride: usize,
) {
    use std::arch::x86_64::*;
    unsafe {
        let v =
            std::array::from_fn::<_, 8, _>(|i| _mm256_loadu_si256(src.add(i * src_stride).cast()));
        let mut x = v;
        let mut y = v;
        for i in (0..8).step_by(2) {
            x[i] = _mm256_unpacklo_epi32(v[i], v[i + 1]);
            x[i + 1] = _mm256_unpackhi_epi32(v[i], v[i + 1]);
        }
        for i in [0, 4] {
            for j in 0..2 {
                y[i + 2 * j] = _mm256_unpacklo_epi64(x[i + j], x[i + j + 2]);
                y[i + 2 * j + 1] = _mm256_unpackhi_epi64(x[i + j], x[i + j + 2]);
            }
        }
        for i in 0..4 {
            _mm256_storeu_si256(
                dst.add(dst_stride * i).cast(),
                _mm256_permute2x128_si256::<0x20>(y[i], y[i + 4]),
            );
            _mm256_storeu_si256(
                dst.add(dst_stride * (i + 4)).cast(),
                _mm256_permute2x128_si256::<0x31>(y[i], y[i + 4]),
            );
        }
    }
}

macro_rules! montgomery_arithmetic {
    ($feature:literal, $reg:ident; $mul:ident, $fixed:ident, $canonical:ident, $add:ident, $sub:ident, $low:ident) => {
        #[inline]
        #[target_feature(enable = $feature)]
        pub fn $mul(a: Vector, b: Vector, r: Vector, modulus: Vector) -> Vector {
            let even = product(a, b);
            let odd = product(shr::<32>(a), shr::<32>(b));
            reduce(even, odd, $low(even, r), $low(odd, r), modulus)
        }

        #[inline]
        #[target_feature(enable = $feature)]
        pub fn $fixed(a: Vector, b: Vector, b_r: Vector, modulus: Vector) -> Vector {
            let high = shr::<32>(a);
            reduce(product(a, b), product(high, b), $low(a, b_r), $low(high, b_r), modulus)
        }

        #[inline]
        #[target_feature(enable = $feature)]
        pub fn $canonical(a: Vector, b: Vector, r: Vector, modulus: Vector) -> Vector {
            let x = $mul(a, b, r, modulus);
            min(x, sub32(x, modulus))
        }

        #[inline]
        #[target_feature(enable = $feature)]
        pub fn $add(a: Vector, b: Vector, modulus: Vector) -> Vector {
            let sum = add32(a, b);
            min(sum, sub32(sum, modulus))
        }

        #[inline]
        #[target_feature(enable = $feature)]
        pub fn $sub(a: Vector, b: Vector, modulus: Vector) -> Vector {
            let diff = sub32(add32(a, modulus), b);
            min(diff, sub32(diff, modulus))
        }

        #[inline]
        #[target_feature(enable = $feature)]
        pub fn $low(a: Vector, b: Vector) -> Vector {
            // LLVM can select VPMULLQ when only the low 32 bits are used.
            let result;
            unsafe {
                std::arch::asm!(
                    "vpmuludq {result}, {a}, {b}",
                    a = in($reg) a, b = in($reg) b, result = lateout($reg) result,
                    options(pure, nomem, nostack, preserves_flags),
                );
            }
            result
        }

        #[inline]
        #[target_feature(enable = $feature)]
        fn reduce(even: Vector, odd: Vector, me: Vector, mo: Vector, modulus: Vector) -> Vector {
            let even = add64(even, product(me, modulus));
            let odd = add64(odd, product(mo, modulus));
            pack(shr::<32>(even), odd)
        }
    };
}

mod avx2 {
    use std::arch::x86_64::{
        __m256i as Vector, _mm256_add_epi32 as add32, _mm256_add_epi64 as add64,
        _mm256_min_epu32 as min, _mm256_mul_epu32 as product, _mm256_srli_epi64 as shr,
        _mm256_sub_epi32 as sub32,
    };
    montgomery_arithmetic!("avx2", ymm_reg; montgomery_mul_256, montgomery_mul_256_fixed,
        montgomery_mul_256_canon, add_mod_256, sub_mod_256, mul_epu32_256);
    #[inline]
    #[target_feature(enable = "avx2")]
    fn pack(even: Vector, odd: Vector) -> Vector {
        std::arch::x86_64::_mm256_blend_epi32::<0xaa>(even, odd)
    }
}

mod avx512 {
    use std::arch::x86_64::{
        __m512i as Vector, _mm512_add_epi32 as add32, _mm512_add_epi64 as add64,
        _mm512_min_epu32 as min, _mm512_mul_epu32 as product, _mm512_srli_epi64 as shr,
        _mm512_sub_epi32 as sub32,
    };
    montgomery_arithmetic!("avx512f", zmm_reg; montgomery_mul_512, montgomery_mul_512_fixed,
        montgomery_mul_512_canon, add_mod_512, sub_mod_512, mul_epu32_512);
    use std::arch::x86_64::_mm512_or_si512 as pack;
}
