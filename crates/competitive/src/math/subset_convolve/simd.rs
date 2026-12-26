use super::{
    SemiRing,
    bitwise_simd::{BitwiseKernel, OR},
    montgomery_simd,
};
use std::arch::x86_64::*;

pub fn convolve<R>(a: &[R::T], b: &[R::T]) -> Option<Vec<R::T>>
where
    R: SemiRing,
{
    let (modulus, one, lhs, _) = R::residue_view(a, &mut [])?;
    let kernel = BitwiseKernel::new(modulus)?;
    assert!(a.len().is_power_of_two());
    let upper = a.len().ilog2() as usize - 3;
    let mut inverse = [1u32; usize::BITS as usize];
    // The first nonunit divides the modulus. Otherwise modulus % i is an earlier unit.
    for i in 2..=upper {
        let rem = modulus % i as u32;
        if rem == 0 {
            return None;
        }
        let q = u64::from(modulus / i as u32) * u64::from(inverse[rem as usize]);
        inverse[i] = modulus - (q % u64::from(modulus)) as u32;
    }
    let mut result = a.to_vec();
    let (.., rhs, output) = R::residue_view(b, &mut result)?;
    // SAFETY: BitwiseKernel::new checked AVX2.
    unsafe { kernel.subset_product(lhs, rhs, output, &inverse[..=upper], one) };
    Some(result)
}

pub fn taylor_shift<R, const TRANSPOSE: bool>(
    input: &[R::T],
    constant: &R::T,
    count: usize,
) -> Option<Vec<R::T>>
where
    R: SemiRing,
{
    let (modulus, one, constant, _) = R::residue_view(std::slice::from_ref(constant), &mut [])?;
    let kernel = BitwiseKernel::new(modulus)?;
    let w = if one == 1 {
        kernel.ring.encode(constant[0] as usize)
    } else {
        constant[0]
    };
    let mut result = vec![R::zero(); count];
    let (.., input, output) = R::residue_view(input, &mut result)?;
    // SAFETY: BitwiseKernel::new checked AVX2.
    unsafe { kernel.horner::<TRANSPOSE>(input, output, w) };
    Some(result)
}

impl BitwiseKernel {
    #[target_feature(enable = "avx2")]
    fn horner<const TRANSPOSE: bool>(self, input: &[u32], output: &mut [u32], w: u32) {
        let p = _mm256_set1_epi32(self.ring.modulus as i32);
        let twice = _mm256_add_epi32(p, p);
        let len = if TRANSPOSE { input.len() } else { output.len() };
        let wr = _mm256_set1_epi32(w.wrapping_mul(self.ring.neg_inverse) as i32);
        let w = _mm256_set1_epi32(w as i32);
        let mut state = [_mm256_setzero_si256(); 8];
        let state = &mut state[..len.div_ceil(8)];
        // Horner in (w+x) shifts one lane left. Its transpose shifts right.
        // At most 2p*w + (2^32-1)p before reduction, hence a product below
        // 3p/2 and a sum below 4p. Only the final values need to be canonical.
        let mul = |v| montgomery_simd::montgomery_mul_256_fixed(v, w, wr, p);
        if TRANSPOSE {
            for (v, row) in state.iter_mut().zip(input.chunks(8)) {
                let mut lanes = [0; 8];
                lanes[..row.len()].copy_from_slice(row);
                // SAFETY: a lane array is exactly one register.
                *v = unsafe { std::mem::transmute::<[u32; 8], __m256i>(lanes) };
            }
            for dest in output {
                let x = _mm256_extract_epi32::<0>(state[0]) as u32;
                *dest = x.min(x.wrapping_sub(self.ring.modulus));
                let mut next = _mm256_setzero_si256();
                for v in state.iter_mut().rev() {
                    let high = _mm256_permute2x128_si256::<33>(*v, next);
                    let shift = _mm256_alignr_epi8::<4>(high, *v);
                    next = *v;
                    *v = montgomery_simd::add_mod_256(mul(*v), shift, twice);
                }
            }
        } else {
            for &a in input.iter().rev() {
                let mut prev = _mm256_set1_epi32(a as i32);
                for v in state.iter_mut() {
                    let low = _mm256_permute2x128_si256::<33>(prev, *v);
                    let shift = _mm256_alignr_epi8::<12>(*v, low);
                    prev = *v;
                    *v = montgomery_simd::add_mod_256(mul(*v), shift, twice);
                }
            }
            for (&v, row) in state.iter().zip(output.chunks_mut(8)) {
                let z = _mm256_min_epu32(v, _mm256_sub_epi32(v, p));
                // SAFETY: a lane array is exactly one register.
                let lanes = unsafe { std::mem::transmute::<__m256i, [u32; 8]>(z) };
                row.copy_from_slice(&lanes[..row.len()]);
            }
        }
    }

    /// Multiplies `a` and `b` into `out`, which holds a copy of `a`.
    #[target_feature(enable = "avx2")]
    fn subset_product(self, a: &[u32], b: &[u32], out: &mut [u32], inverse: &[u32], one: u32) {
        let modulus = _mm256_set1_epi32(self.ring.modulus as i32);
        let scale = |v: &[u32; 8], w: u32| {
            let w_r = _mm256_set1_epi32(w.wrapping_mul(self.ring.neg_inverse) as i32);
            let w = _mm256_set1_epi32(w as i32);
            // SAFETY: both types have exactly 256 bits.
            let v = unsafe { std::mem::transmute::<[u32; 8], __m256i>(*v) };
            let z = montgomery_simd::montgomery_mul_256_fixed(v, w, w_r, modulus);
            _mm256_min_epu32(z, _mm256_sub_epi32(z, modulus))
        };
        // Pairs must be disjoint in the lowest three variables but may intersect in the others.
        let union_product = |a: &mut [u32], b: &mut [u32]| {
            self.product::<OR>(a, b, &|a, b| self.multiply_block_disjoint_low(a, b));
        };
        let upper = inverse.len() - 1;
        let mut work = b.to_vec();
        union_product(out, &mut work);
        let (x, y) = work.split_at_mut(a.len() / 2);
        let mut weights = vec![0; x.len() / 8];
        // Subtract the pairs whose intersection I in the upper variables is not empty.
        // With w_i(S) = product_{j in S-i} i/(i-j), the sum of w_i(I) over i in I is one
        // by Lagrange interpolation. Scaling A and B by w_i and their union by 1/w_i
        // leaves the weight w_i(I).
        for i in 1..=upper {
            let bit = 1usize << (i - 1);
            // The k-th mask that contains variable i.
            let containing = |k: usize| k + (k & bit.wrapping_neg()) + bit;
            for reciprocal in [false, true] {
                weights[0] = self.ring.encode(1);
                let mut len = 1;
                for j in 1..=upper {
                    if i == j {
                        continue;
                    }
                    let diff = i.abs_diff(j);
                    let (num, den) = if reciprocal { (diff, i) } else { (i, diff) };
                    let w = num as u64 * u64::from(inverse[den]) % u64::from(self.ring.modulus);
                    let w = if i < j {
                        self.ring.modulus - w as u32
                    } else {
                        w as u32
                    };
                    let w = self.ring.encode(w as usize);
                    let (low, high) = weights[..2 * len].split_at_mut(len);
                    for (high, &low) in high.iter_mut().zip(low.iter()) {
                        *high = self.ring.multiply(low, w);
                    }
                    len *= 2;
                }
                if reciprocal {
                    for (k, (&w, x)) in weights.iter().zip(x.as_chunks::<8>().0).enumerate() {
                        let out = &mut out.as_chunks_mut::<8>().0[containing(k)];
                        // SAFETY: the arrays are exactly one vector wide.
                        unsafe {
                            let v = _mm256_loadu_si256(out.as_ptr().cast());
                            let z = montgomery_simd::sub_mod_256(v, scale(x, w), modulus);
                            _mm256_storeu_si256(out.as_mut_ptr().cast(), z);
                        }
                    }
                } else {
                    for (k, ((x, y), &w)) in x
                        .as_chunks_mut::<8>()
                        .0
                        .iter_mut()
                        .zip(y.as_chunks_mut::<8>().0)
                        .zip(&weights)
                        .enumerate()
                    {
                        let a = &a.as_chunks::<8>().0[containing(k)];
                        let b = &b.as_chunks::<8>().0[containing(k)];
                        // SAFETY: the arrays are exactly one vector wide.
                        unsafe {
                            _mm256_storeu_si256(x.as_mut_ptr().cast(), scale(a, w));
                            _mm256_storeu_si256(y.as_mut_ptr().cast(), scale(b, w));
                        }
                    }
                    union_product(x, y);
                }
            }
        }
        if one == 1 {
            let factor = self.ring.encode(self.ring.encode(1) as usize);
            for x in out {
                *x = self.ring.multiply(*x, factor);
            }
        }
    }

    #[target_feature(enable = "avx2")]
    fn multiply_block_disjoint_low(self, a: &mut [u32], b: &mut [u32]) {
        self.transform_rows::<OR, false, 8>(a);
        self.transform_rows::<OR, false, 8>(b);
        let modulus = _mm256_set1_epi32(self.ring.modulus as i32);
        let neg_inverse = _mm256_set1_epi32(self.ring.neg_inverse as i32);
        for (x, y) in a
            .as_chunks_mut::<8>()
            .0
            .iter_mut()
            .zip(b.as_chunks::<8>().0)
        {
            // Each 64-bit lane holds both coefficients of the lowest variable.
            // SAFETY: the arrays and vector have identical size and admit all bit patterns.
            let (u, v) = unsafe {
                (
                    std::mem::transmute::<[u32; 8], __m256i>(*x),
                    std::mem::transmute::<[u32; 8], __m256i>(*y),
                )
            };
            let mut even = _mm256_setzero_si256();
            let mut odd = _mm256_setzero_si256();
            let mut accumulate = |a, b| {
                even = _mm256_add_epi64(even, _mm256_mul_epu32(a, b));
                let a1 = _mm256_srli_epi64::<32>(a);
                let b1 = _mm256_srli_epi64::<32>(b);
                let cross = _mm256_add_epi64(_mm256_mul_epu32(a1, b), _mm256_mul_epu32(a, b1));
                odd = _mm256_add_epi64(odd, cross);
            };
            let high = _mm256_permute2x128_si256::<8>(u, u);
            accumulate(u, _mm256_permute4x64_epi64::<0>(v));
            accumulate(_mm256_slli_si256::<8>(u), _mm256_permute4x64_epi64::<85>(v));
            accumulate(high, _mm256_permute4x64_epi64::<170>(v));
            accumulate(
                _mm256_slli_si256::<8>(high),
                _mm256_permute4x64_epi64::<255>(v),
            );
            // At most eight products: s < 8p² and the correction is below 2^32 p,
            // so the result is below 3p.
            let adjust = |s| {
                let q = _mm256_mul_epu32(s, neg_inverse);
                _mm256_add_epi64(s, _mm256_mul_epu32(q, modulus))
            };
            let even = _mm256_srli_epi64::<32>(adjust(even));
            let sum = _mm256_blend_epi32::<170>(even, adjust(odd));
            let reduce = |x| _mm256_min_epu32(x, _mm256_sub_epi32(x, modulus));
            let sum = reduce(reduce(sum));
            // SAFETY: same representation as the inputs.
            *x = unsafe { std::mem::transmute::<__m256i, [u32; 8]>(sum) };
        }
        self.transform_rows::<OR, true, 8>(a);
    }
}
