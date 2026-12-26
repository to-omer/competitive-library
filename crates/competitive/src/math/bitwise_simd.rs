use super::{SemiRing, montgomery_simd::*};
use std::arch::x86_64::*;

pub const AND: u8 = 0;
pub const OR: u8 = 1;
pub const XOR: u8 = 2;

#[derive(Clone, Copy)]
pub struct BitwiseKernel {
    pub ring: Montgomery,
    wide: bool,
}

/// Writes the product to `a` and overwrites `b`.
/// Returns `None` with both unchanged if the length, the ring or the CPU is unsupported.
pub fn convolve<R, const KIND: u8>(a: &mut [R::T], b: &mut [R::T]) -> Option<()>
where
    R: SemiRing,
{
    if a.len() < 64 || !a.len().is_power_of_two() {
        return None;
    }
    let (modulus, one, _, a) = R::residue_view(&[], a)?;
    let kernel = BitwiseKernel::new(modulus)?;
    let (.., b) = R::residue_view(&[], b)?;
    // Two Montgomery multiplications consume two factors of 2^32.
    let mut factor = kernel.ring.encode(1);
    if one == 1 {
        factor = kernel.ring.encode(factor as usize);
    }
    if KIND == XOR {
        for _ in 0..a.len().trailing_zeros() {
            factor = (factor + (factor & 1) * modulus) >> 1;
        }
    }
    // SAFETY: BitwiseKernel::new checked AVX2.
    unsafe {
        kernel.product::<KIND>(a, b, &|a, b| {
            kernel.multiply_block::<KIND>(a, b, factor);
        });
    }
    Some(())
}

impl BitwiseKernel {
    pub fn new(modulus: u32) -> Option<Self> {
        if modulus <= 1
            || modulus >= 1 << 30
            || modulus.is_multiple_of(2)
            || !is_x86_feature_detected!("avx2")
        {
            return None;
        }
        Some(Self {
            ring: Montgomery::new(modulus),
            wide: is_x86_feature_detected!("avx512f"),
        })
    }

    /// Transforms the upper variables of both factors, multiplies the remaining blocks
    /// into `a` by `leaf`, and undoes the transform of `a`.
    #[target_feature(enable = "avx2")]
    pub fn product<const KIND: u8>(
        self,
        a: &mut [u32],
        b: &mut [u32],
        leaf: &impl Fn(&mut [u32], &mut [u32]),
    ) {
        // Both blocks of this length fit in a 32 KiB L1 data cache.
        if a.len() <= 4096 {
            return leaf(a, b);
        }
        let stride = a.len() / 8;
        self.stage::<KIND, false, 8>(a);
        self.stage::<KIND, false, 8>(b);
        for (a, b) in a.chunks_exact_mut(stride).zip(b.chunks_exact_mut(stride)) {
            self.product::<KIND>(a, b, leaf);
        }
        self.stage::<KIND, true, 8>(a);
    }

    #[inline]
    #[target_feature(enable = "avx2")]
    pub fn transform_rows<const KIND: u8, const UNDO: bool, const WIDTH: usize>(
        self,
        a: &mut [u32],
    ) {
        let mut block = a.len();
        while block >= WIDTH * 8 {
            for chunk in a.chunks_exact_mut(block) {
                self.stage::<KIND, UNDO, 8>(chunk);
            }
            block /= 8;
        }
        if block == WIDTH * 4 {
            for chunk in a.chunks_exact_mut(WIDTH * 4) {
                self.stage::<KIND, UNDO, 4>(chunk);
            }
        } else if block == WIDTH * 2 {
            for chunk in a.chunks_exact_mut(WIDTH * 2) {
                self.stage::<KIND, UNDO, 2>(chunk);
            }
        }
    }

    #[inline]
    #[target_feature(enable = "avx2")]
    fn stage<const KIND: u8, const UNDO: bool, const N: usize>(self, a: &mut [u32]) {
        if self.wide && a.len() >= 16 * N {
            // SAFETY: only new can construct a wide kernel, after checking AVX-512F.
            unsafe { stage512::<KIND, UNDO, N>(a, self.ring.modulus) };
        } else {
            stage256::<KIND, UNDO, N>(a, self.ring.modulus);
        }
    }

    #[target_feature(enable = "avx2")]
    fn multiply_block<const KIND: u8>(self, a: &mut [u32], b: &mut [u32], factor: u32) {
        self.transform_transposed::<KIND, false>(a);
        self.transform_transposed::<KIND, false>(b);
        let modulus = _mm256_set1_epi32(self.ring.modulus as i32);
        let neg_inverse = _mm256_set1_epi32(self.ring.neg_inverse as i32);
        let factor_r = _mm256_set1_epi32(factor.wrapping_mul(self.ring.neg_inverse) as i32);
        let factor = _mm256_set1_epi32(factor as i32);
        for (x, y) in a
            .as_chunks_mut::<8>()
            .0
            .iter_mut()
            .zip(b.as_chunks::<8>().0)
        {
            // SAFETY: each array contains exactly one vector.
            unsafe {
                let u = _mm256_loadu_si256(x.as_ptr().cast());
                let v = _mm256_loadu_si256(y.as_ptr().cast());
                // scaled is below 2p, so the next product is below 3p/2 before its final reduction.
                let scaled = montgomery_mul_256_fixed(u, factor, factor_r, modulus);
                let z = montgomery_mul_256_canon(scaled, v, neg_inverse, modulus);
                _mm256_storeu_si256(x.as_mut_ptr().cast(), z);
            }
        }
        self.transform_transposed::<KIND, true>(a);
    }

    // The forward transform leaves each tile of 64 values transposed as 8x8,
    // and the inverse transform transposes it back.
    #[inline]
    #[target_feature(enable = "avx2")]
    fn transform_transposed<const KIND: u8, const UNDO: bool>(self, a: &mut [u32]) {
        self.transform_rows::<KIND, UNDO, 64>(a);
        let modulus = _mm256_set1_epi32(self.ring.modulus as i32);
        for tile in a.as_chunks_mut::<64>().0 {
            // SAFETY: the tile and the register array have the same size and admit all bit patterns.
            let mut v = unsafe { std::mem::transmute::<[u32; 64], [__m256i; 8]>(*tile) };
            butterflies::<KIND, UNDO, 8>(&mut v, modulus);
            for j in (0..8).step_by(2) {
                let (x, y) = (v[j], v[j + 1]);
                v[j] = _mm256_unpacklo_epi32(x, y);
                v[j + 1] = _mm256_unpackhi_epi32(x, y);
            }
            for j in [0, 4] {
                let [x, y, z, w] = [v[j], v[j + 1], v[j + 2], v[j + 3]];
                v[j] = _mm256_unpacklo_epi64(x, z);
                v[j + 1] = _mm256_unpackhi_epi64(x, z);
                v[j + 2] = _mm256_unpacklo_epi64(y, w);
                v[j + 3] = _mm256_unpackhi_epi64(y, w);
            }
            for i in 0..4 {
                let (x, y) = (v[i], v[i + 4]);
                v[i] = _mm256_permute2x128_si256::<32>(x, y);
                v[i + 4] = _mm256_permute2x128_si256::<49>(x, y);
            }
            butterflies::<KIND, UNDO, 8>(&mut v, modulus);
            // SAFETY: same representation as above.
            *tile = unsafe { std::mem::transmute::<[__m256i; 8], [u32; 64]>(v) };
        }
    }
}

macro_rules! stages {
    ($feature:literal, $lanes:literal, $vector:ty, $stage:ident, $butterflies:ident,
     $splat:ident, $load:ident, $store:ident, $add:ident, $sub:ident) => {
        #[inline]
        #[target_feature(enable = $feature)]
        fn $stage<const KIND: u8, const UNDO: bool, const N: usize>(a: &mut [u32], modulus: u32) {
            let p = $splat(modulus as i32);
            let stride = a.len() / ($lanes * N);
            // SAFETY: N rows of stride vectors fit in the slice.
            unsafe {
                let ptr = a.as_mut_ptr().cast::<$vector>();
                for pos in 0..stride {
                    let mut rows: [$vector; N] =
                        std::array::from_fn(|i| $load(ptr.add(pos + i * stride)));
                    $butterflies::<KIND, UNDO, N>(&mut rows, p);
                    for (i, &row) in rows.iter().enumerate() {
                        $store(ptr.add(pos + i * stride), row);
                    }
                }
            }
        }

        #[inline]
        #[target_feature(enable = $feature)]
        fn $butterflies<const KIND: u8, const UNDO: bool, const N: usize>(
            v: &mut [$vector; N],
            p: $vector,
        ) {
            let mut layer = |bit: usize| {
                for i in 0..N {
                    if i & bit == 0 {
                        let (x, y) = (v[i], v[i | bit]);
                        if KIND == XOR {
                            v[i] = $add(x, y, p);
                            v[i | bit] = $sub(x, y, p);
                        } else if KIND == OR {
                            v[i | bit] = if UNDO { $sub(y, x, p) } else { $add(y, x, p) };
                        } else {
                            v[i] = if UNDO { $sub(x, y, p) } else { $add(x, y, p) };
                        }
                    }
                }
            };
            layer(1);
            if N >= 4 {
                layer(2);
            }
            if N >= 8 {
                layer(4);
            }
        }
    };
}

stages!(
    "avx2",
    8,
    __m256i,
    stage256,
    butterflies,
    _mm256_set1_epi32,
    _mm256_loadu_si256,
    _mm256_storeu_si256,
    add_mod_256,
    sub_mod_256
);
stages!(
    "avx512f",
    16,
    __m512i,
    stage512,
    butterflies512,
    _mm512_set1_epi32,
    _mm512_loadu_si512,
    _mm512_storeu_si512,
    add_mod_512,
    sub_mod_512
);
