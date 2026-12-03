use super::{MInt, MIntBase, advise_huge_pages};
use std::arch::x86_64::*;

struct Kernel {
    modulus: u32,
    inverse: u32,
}

macro_rules! load {
    (8, $ptr:expr, $mask:ident) => {{
        let _ = $mask;
        _mm256_loadu_si256($ptr)
    }};
    (16, $ptr:expr, $mask:ident) => {
        _mm512_maskz_loadu_epi32($mask, $ptr)
    };
}

macro_rules! store {
    (8, $ptr:expr, $mask:ident, $value:ident) => {
        _mm256_storeu_si256($ptr, $value)
    };
    (16, $ptr:expr, $mask:ident, $value:ident) => {
        _mm512_mask_storeu_epi32($ptr, $mask, $value)
    };
}

macro_rules! leaf {
    ($feature:literal, $name:ident, $rows:literal, $lanes:tt,
        $set64:ident, $set32:ident, $zero:ident, $odd:expr,
        $add64:ident, $mul:ident, $min32:ident, $sub32:ident, $shr:ident, $or:ident
    ) => {
        // The matrices hold the full padded shape. The output is disjoint from both inputs.
        // All dimensions are multiples of eight, and the modulus is odd and below 2^30.
        #[inline]
        #[target_feature(enable = $feature)]
        unsafe fn $name<const FIXED: bool>(
            a: *const u32,
            b: *const u32,
            c: *mut u32,
            shape: (usize, usize, usize),
            kernel: &Kernel,
        ) {
            let (n, m, p) = if FIXED { (64, 64, 64) } else { shape };
            let modulus = kernel.modulus;
            let bound = $set64(((2 * modulus as u64) << 32) as i64);
            let mv = $set32(modulus as i32);
            let rv = $set32(kernel.inverse as i32);
            for i in (0..n).step_by($rows) {
                for j in (0..p).step_by($lanes) {
                    let mask = if j + $lanes <= p { 0xffff } else { 0xff };
                    let mut lo = [$zero(); $rows];
                    let mut hi = lo;
                    for first in (0..m).step_by(8) {
                        for k in first..first + 8 {
                            // SAFETY: padding covers the active columns and every row in the tile.
                            let b0 = unsafe { load!($lanes, b.add(k * p + j).cast(), mask) };
                            let b1 = $odd(b0);
                            for t in 0..$rows {
                                let factor = $set32(unsafe { *a.add((i + t) * m + k) } as i32);
                                lo[t] = $add64(lo[t], $mul(factor, b0));
                                hi[t] = $add64(hi[t], $mul(factor, b1));
                            }
                        }
                        // Eight products add less than 2*p*2^32. Reduce the high word
                        // modulo 2*p, leaving the low word intact.
                        for t in 0..$rows {
                            lo[t] = $min32(lo[t], $sub32(lo[t], bound));
                            hi[t] = $min32(hi[t], $sub32(hi[t], bound));
                        }
                    }
                    for t in 0..$rows {
                        let x = $add64(lo[t], $mul($mul(lo[t], rv), mv));
                        let y = $add64(hi[t], $mul($mul(hi[t], rv), mv));
                        let x = $or($shr::<32>(x), y);
                        let x = $min32(x, $sub32(x, mv));
                        let x = $min32(x, $sub32(x, mv));
                        // SAFETY: the active lanes fit the same padded tile.
                        unsafe { store!($lanes, c.add((i + t) * p + j).cast(), mask, x) };
                    }
                }
            }
        }
    };
}

leaf!(
    "avx2",
    leaf_avx2,
    4,
    8,
    _mm256_set1_epi64x,
    _mm256_set1_epi32,
    _mm256_setzero_si256,
    _mm256_shuffle_epi32::<0xf5>,
    _mm256_add_epi64,
    _mm256_mul_epu32,
    _mm256_min_epu32,
    _mm256_sub_epi32,
    _mm256_srli_epi64,
    _mm256_or_si256
);
leaf!(
    "avx512f",
    leaf_avx512,
    4,
    16,
    _mm512_set1_epi64,
    _mm512_set1_epi32,
    _mm512_setzero_si512,
    _mm512_srli_epi64::<32>,
    _mm512_add_epi64,
    _mm512_mul_epu32,
    _mm512_min_epu32,
    _mm512_sub_epi32,
    _mm512_srli_epi64,
    _mm512_or_si512
);

// All three ranges are valid for len elements, a multiple of eight. The output may alias either input.
#[inline]
#[target_feature(enable = "avx2")]
unsafe fn combine<const SUB: bool>(
    a: *const u32,
    b: *const u32,
    c: *mut u32,
    len: usize,
    modulus: u32,
) {
    unsafe {
        let modulus = _mm256_set1_epi32(modulus as i32);
        for i in (0..len).step_by(8) {
            let a = _mm256_loadu_si256(a.add(i).cast());
            let b = _mm256_loadu_si256(b.add(i).cast());
            let v = if SUB {
                _mm256_sub_epi32(_mm256_add_epi32(a, modulus), b)
            } else {
                _mm256_add_epi32(a, b)
            };
            let v = _mm256_min_epu32(v, _mm256_sub_epi32(v, modulus));
            _mm256_storeu_si256(c.add(i).cast(), v);
        }
    }
}

// Matrices cover the padded shape and work holds a third of their combined size.
// The AVX512 instantiation also requires AVX-512F.
#[target_feature(enable = "avx2")]
unsafe fn multiply<const AVX512: bool>(
    a: *const u32,
    b: *const u32,
    c: *mut u32,
    shape: (usize, usize, usize),
    depth: usize,
    work: *mut u32,
    kernel: &Kernel,
) {
    unsafe {
        let (n, m, p) = shape;
        let modulus = kernel.modulus;
        if depth == 0 {
            if AVX512 {
                if shape == (64, 64, 64) {
                    leaf_avx512::<true>(a, b, c, shape, kernel);
                } else {
                    leaf_avx512::<false>(a, b, c, shape, kernel);
                }
            } else {
                leaf_avx2::<false>(a, b, c, shape, kernel);
            }
            return;
        }
        let (n, m, p) = (n / 2, m / 2, p / 2);
        let (s, t, q) = (work, work.add(n * m), work.add(n * m + m * p));
        let work = q.add(n * p);
        let (a00, a01, a10, a11) = (a, a.add(n * m), a.add(2 * n * m), a.add(3 * n * m));
        let (b00, b01, b10, b11) = (b, b.add(m * p), b.add(2 * m * p), b.add(3 * m * p));
        let (c00, c01, c10, c11) = (c, c.add(n * p), c.add(2 * n * p), c.add(3 * n * p));
        multiply::<AVX512>(a00, b00, c11, (n, m, p), depth - 1, work, kernel);
        multiply::<AVX512>(a01, b10, c00, (n, m, p), depth - 1, work, kernel);
        combine::<false>(c00, c11, c00, n * p, modulus);
        combine::<false>(a10, a11, s, n * m, modulus);
        combine::<true>(b01, b00, t, m * p, modulus);
        multiply::<AVX512>(s, t, c01, (n, m, p), depth - 1, work, kernel);
        combine::<true>(s, a00, s, n * m, modulus);
        combine::<true>(b11, t, t, m * p, modulus);
        multiply::<AVX512>(s, t, c10, (n, m, p), depth - 1, work, kernel);
        combine::<false>(c11, c10, c10, n * p, modulus);
        combine::<true>(a01, s, s, n * m, modulus);
        multiply::<AVX512>(s, b11, q, (n, m, p), depth - 1, work, kernel);
        combine::<false>(c10, c01, c11, n * p, modulus);
        combine::<false>(c11, q, c01, n * p, modulus);
        combine::<true>(t, b10, t, m * p, modulus);
        multiply::<AVX512>(a11, t, q, (n, m, p), depth - 1, work, kernel);
        combine::<true>(c10, q, c10, n * p, modulus);
        combine::<true>(a00, a10, s, n * m, modulus);
        combine::<true>(b11, b01, t, m * p, modulus);
        multiply::<AVX512>(s, t, q, (n, m, p), depth - 1, work, kernel);
        combine::<false>(c10, q, c10, n * p, modulus);
        combine::<false>(c11, q, c11, n * p, modulus);
    }
}

fn blocks(rows: usize, cols: usize, depth: usize) -> impl Iterator<Item = (usize, usize, usize)> {
    (0..1usize << (2 * depth)).map(move |block| {
        let (mut row, mut col) = (0, 0);
        for bit in 0..depth {
            row |= (block >> (2 * bit + 1) & 1) << bit;
            col |= (block >> (2 * bit) & 1) << bit;
        }
        (
            block * (rows >> depth) * (cols >> depth),
            row * (rows >> depth),
            col * (cols >> depth),
        )
    })
}

impl<M> MInt<M>
where
    M: MIntBase<Inner = u32>,
{
    /// Uses a SIMD matrix product for canonical raw residues. Set `MONTGOMERY`
    /// for residues encoded with radix 2^32.
    /// Returns `None` without AVX2, with a dimension below 32, or unless the
    /// modulus is odd and strictly between 1 and 2^30.
    pub fn try_matrix_product_simd<const MONTGOMERY: bool>(
        a: &[Vec<Self>],
        b: &[Vec<Self>],
    ) -> Option<Vec<Vec<Self>>> {
        let modulus = M::get_mod();
        if a.len() < 32
            || b.len() < 32
            || b[0].len() < 32
            || modulus <= 1
            || modulus >= 1 << 30
            || modulus % 2 == 0
            || !is_x86_feature_detected!("avx2")
        {
            return None;
        }
        let scale = if MONTGOMERY {
            1
        } else {
            ((1u64 << 32) % modulus as u64) as u32
        };
        // SAFETY: AVX2 was detected.
        Some(unsafe { Self::matrix_product(a, b, modulus, scale) })
    }

    #[target_feature(enable = "avx2")]
    fn matrix_product(
        a: &[Vec<Self>],
        b: &[Vec<Self>],
        modulus: u32,
        scale: u32,
    ) -> Vec<Vec<Self>> {
        let avx512 = is_x86_feature_detected!("avx512f");
        let (n, m, p) = (a.len(), b.len(), b.first().map_or(0, Vec::len));
        assert!(a.iter().all(|row| row.len() == m));
        assert!(b.iter().all(|row| row.len() == p));
        let alignment = if n.min(m).min(p) <= 64 { 8 } else { 32 };
        let (nn, mm, pp) = (
            n.div_ceil(alignment) * alignment,
            m.div_ceil(alignment) * alignment,
            p.div_ceil(alignment) * alignment,
        );
        let mut depth = 0;
        let (mut x, mut y, mut z) = (nn, mm, pp);
        while x.min(y).min(z) > 64 && x % 16 == 0 && y % 16 == 0 && z % 16 == 0 {
            depth += 1;
            x /= 2;
            y /= 2;
            z /= 2;
        }
        let (a_len, b_len, c_len) = (
            nn.checked_mul(mm).expect("matrix too large"),
            mm.checked_mul(pp).expect("matrix too large"),
            nn.checked_mul(pp).expect("matrix too large"),
        );
        let entries = a_len
            .checked_add(b_len)
            .and_then(|size| size.checked_add(c_len))
            .expect("matrix too large");
        // A recursive level uses one quarter of its parent's storage; siblings reuse it.
        let size = entries.checked_add(entries / 3).expect("matrix too large");
        let mut data = if size >= 1 << 20 {
            let mut data = Vec::with_capacity(size);
            advise_huge_pages(&mut data);
            data.resize(size, 0u32);
            data
        } else {
            vec![0u32; size]
        };
        let quotient = (((scale as u64) << 32) / modulus as u64) as u32;
        let mut inverse = 1u32;
        for _ in 0..5 {
            inverse = inverse.wrapping_mul(2u32.wrapping_sub(modulus.wrapping_mul(inverse)));
        }
        let inverse = inverse.wrapping_neg();
        for (offset, row, col) in blocks(nn, mm, depth) {
            let (nr, nc) = (nn >> depth, mm >> depth);
            for (i, source) in a.iter().skip(row).take(nr).enumerate() {
                let start = offset + i * nc;
                for (dst, src) in data[start..start + nc]
                    .iter_mut()
                    .zip(source.iter().skip(col))
                {
                    let x = src.into_raw();
                    let q = ((x as u64 * quotient as u64) >> 32) as u32;
                    let x = x.wrapping_mul(scale).wrapping_sub(q.wrapping_mul(modulus));
                    *dst = x.min(x.wrapping_sub(modulus));
                }
            }
        }
        for (offset, row, col) in blocks(mm, pp, depth) {
            let (nr, nc) = (mm >> depth, pp >> depth);
            for (i, source) in b.iter().skip(row).take(nr).enumerate() {
                let start = a_len + offset + i * nc;
                for (dst, src) in data[start..start + nc]
                    .iter_mut()
                    .zip(source.iter().skip(col))
                {
                    *dst = src.into_raw();
                }
            }
        }
        let kernel = Kernel { modulus, inverse };
        // SAFETY: padding keeps every leaf dimension divisible by eight. The three matrices
        // and the geometric scratch space are disjoint parts of the allocated buffer.
        unsafe {
            let ptr = data.as_mut_ptr();
            let b = ptr.add(a_len);
            let c = b.add(b_len);
            let work = ptr.add(entries);
            let shape = (nn, mm, pp);
            if avx512 {
                multiply::<true>(ptr, b, c, shape, depth, work, &kernel);
            } else {
                multiply::<false>(ptr, b, c, shape, depth, work, &kernel);
            }
        }
        let mut result: Vec<_> = (0..n).map(|_| Vec::with_capacity(p)).collect();
        // For a fixed row, Morton order visits the blocks from left to right.
        for (offset, row, col) in blocks(nn, pp, depth) {
            let (nr, nc) = (nn >> depth, pp >> depth);
            let len = p.saturating_sub(col).min(nc);
            for (i, row) in result.iter_mut().skip(row).take(nr).enumerate() {
                let start = a_len + b_len + offset + i * nc;
                row.extend(
                    data[start..start + len]
                        .iter()
                        .copied()
                        .map(MInt::new_unchecked),
                );
            }
        }
        result
    }
}
