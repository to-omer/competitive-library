use super::super::advise_huge_pages;
use super::{Cow, Field, Invertible, Matrix, MatrixData, SemiRing};
use std::arch::x86_64::*;

pub struct Kernel {
    scale: u32,
    modulus: u32,
    inverse: u32,
}

impl Kernel {
    pub fn new<R>() -> Option<Self>
    where
        R: SemiRing,
    {
        let (modulus, one, _, _) = R::residue_view(&[], &mut [])?;
        if modulus <= 1
            || modulus >= 1 << 30
            || modulus % 2 == 0
            || !is_x86_feature_detected!("avx2")
        {
            return None;
        }
        let mut inverse = 1u32;
        for _ in 0..5 {
            inverse = inverse.wrapping_mul(2u32.wrapping_sub(modulus.wrapping_mul(inverse)));
        }
        let scale = if one == 1 {
            ((1u64 << 32) % modulus as u64) as u32
        } else {
            1
        };
        Some(Self {
            modulus,
            inverse: inverse.wrapping_neg(),
            scale,
        })
    }

    #[target_feature(enable = "avx2")]
    pub fn product<R, D>(&self, a: Cow<'_, Matrix<R, D>>, b: &Matrix<R, D>) -> Matrix<R, D>
    where
        R: SemiRing,
        D: MatrixData<R::T>,
    {
        let (n, m) = a.shape;
        let p = b.shape.1;
        let alignment = if n.min(m).min(p) <= 64 { 8 } else { 32 };
        let (nn, mm, pp) = (
            n.next_multiple_of(alignment),
            m.next_multiple_of(alignment),
            p.next_multiple_of(alignment),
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
        let mut data = buffer(size, a_len + b_len);
        let (output, work) = data.spare_capacity_mut().split_at_mut(c_len);
        let output = output.as_mut_ptr().cast::<u32>();
        let work = work.as_mut_ptr().cast::<u32>();
        let (left, right) = data.split_at_mut(a_len);
        self.pack(a.as_ref(), left, nn, mm, depth, self.scale);
        self.pack(b, right, mm, pp, depth, 1);
        // SAFETY: new checked AVX2. The four disjoint regions cover the padded
        // shapes and geometric scratch. Each leaf writes every element before
        // the parent reads it, including all padding in the output.
        let output = unsafe {
            let run = if is_x86_feature_detected!("avx512f") {
                multiply::<true, false>
            } else if (x, y, z) == (64, 64, 64) {
                pack_pairs(left, right, self.modulus);
                multiply::<false, true>
            } else {
                multiply::<false, false>
            };
            run(
                left.as_ptr(),
                right.as_ptr(),
                output,
                (nn, mm, pp),
                depth,
                work,
                self,
            );
            std::slice::from_raw_parts(output, c_len)
        };
        let mut result = match a {
            Cow::Owned(a) if m == p => a,
            _ if depth == 0 => {
                let rows = output.chunks_exact(pp).take(n).map(|row| {
                    row[..p].iter().map(|&word| {
                        let mut value = R::zero();
                        R::residue_view(&[], std::slice::from_mut(&mut value))
                            .unwrap()
                            .3[0] = word;
                        value
                    })
                });
                return Matrix {
                    shape: (n, p),
                    data: D::from_rows((n, p), rows),
                    _marker: std::marker::PhantomData,
                };
            }
            _ => Matrix {
                shape: (n, p),
                data: D::from_rows((n, p), (0..n).map(|_| std::iter::repeat_n(R::zero(), p))),
                _marker: std::marker::PhantomData,
            },
        };
        self.unpack(output, &mut result, nn, pp, depth, 1);
        result
    }

    #[target_feature(enable = "avx2")]
    pub fn inverse<R, const ADJUGATE: bool>(&self, a: &Matrix<R>) -> Option<Matrix<R>>
    where
        R: Field<T: PartialEq, Additive: Invertible, Multiplicative: Invertible>,
    {
        let n = a.shape.0;
        let sparse_limit = if n < 160 { n * n / 8 } else { 5 * n };
        let mut empty = 0;
        let mut nonzero = 0;
        for row in &a.data {
            let mut entries = row.iter().filter(|x| !R::is_zero(x));
            if entries.next().is_none() {
                if !ADJUGATE {
                    return None;
                }
                empty += 1;
                if empty == 2 {
                    return Some(Matrix::zeros(a.shape));
                }
            } else if nonzero <= sparse_limit {
                nonzero += 1 + entries.count();
            }
        }
        if !ADJUGATE {
            let padded = n.next_multiple_of(64) > n + n / 10;
            let split = n < 88 || padded && (n >= 128 || nonzero <= sparse_limit);
            // A zero r by (h - r + 1) corner makes the leading h-square singular.
            let singular_corner = split && {
                let h = n / 2;
                let r = a.data[..h]
                    .iter()
                    .take_while(|row| R::is_zero(&row[0]))
                    .count();
                r > 0
                    && a.data[..r]
                        .iter()
                        .all(|row| row[1..=h - r].iter().all(R::is_zero))
            };
            if nonzero <= sparse_limit.min(8 * n) || singular_corner {
                return a.inverse_by_elimination::<false>();
            }
            if split {
                return a.inverse_by_blocks();
            }
        }
        let mut free = None;
        for j in 0..n {
            if a.data.iter().all(|row| R::is_zero(&row[j])) {
                if !ADJUGATE {
                    return None;
                }
                if free.replace(j).is_some() {
                    return Some(Matrix::zeros(a.shape));
                }
            }
        }
        if ADJUGATE && (nonzero <= sparse_limit || n.next_multiple_of(16) > n + n / 8) {
            return a.inverse_by_elimination::<ADJUGATE>();
        }
        let shift = a
            .data
            .iter()
            .position(|row| !R::is_zero(&row[0]))
            .unwrap_or(0);
        // A reversed triangular matrix needs no elimination below its pivots.
        if shift == n - 1
            && a.data
                .iter()
                .enumerate()
                .all(|(i, row)| row[..n - 1 - i].iter().all(R::is_zero))
        {
            return a.inverse_by_elimination::<ADJUGATE>();
        }
        // Adding the last row breaks repeated singular prefixes. For adjugates,
        // spread row and column dependencies to the trailing block as well.
        let mix = !R::is_zero(&a[n - 1][0]);
        let count = if ADJUGATE { n - 1 } else { 1 };
        let free = free.filter(|&j| j != n - 1);
        let mut a = Cow::Borrowed(a);
        if shift != 0 {
            a.to_mut().data.rotate_left(shift);
        } else if mix {
            let data = &mut a.to_mut().data;
            let (rows, last) = data.split_at_mut(n - 1);
            for row in &mut rows[..count] {
                for (x, y) in row.iter_mut().zip(&last[0]) {
                    R::add_assign(x, y);
                }
            }
            if ADJUGATE {
                for row in data {
                    let (cols, last) = row.split_at_mut(n - 1);
                    for x in cols {
                        R::add_assign(x, &last[0]);
                    }
                }
            }
        }
        if let Some(col) = free {
            for row in &mut a.to_mut().data {
                row.swap(col, n - 1);
            }
        }
        let mut blocks_count = n.div_ceil(32).next_power_of_two();
        while blocks_count > 2
            && n.div_ceil(blocks_count / 2) <= 96
            && n.next_multiple_of(8 * blocks_count) > n + n / 12
        {
            blocks_count /= 2;
        }
        let size = n.next_multiple_of(8 * blocks_count);
        let depth = blocks_count.ilog2() as usize;
        let len = size * size;
        let mut data = buffer(2 * len, 2 * len);
        let (packed, work) = data.split_at_mut(len);
        self.pack(a.as_ref(), packed, size, size, depth, 1);
        let w = size >> depth;
        let (_, one, _, _) = R::residue_view(&[], &mut []).unwrap();
        for (start, r, c) in blocks(size, size, depth) {
            if r == c {
                for i in n.saturating_sub(r)..w {
                    packed[start + i * (w + 1)] = one;
                }
            }
        }
        // If the input uses scale s, store the inverse at scale 2^64/s.
        // Then A^-1 B and C A^-1 have scale 2^32, so the Schur complement keeps s.
        let mut det = R::one();
        // SAFETY: AVX2 was checked in new. Both buffers hold a full padded square.
        let ok = unsafe {
            if is_x86_feature_detected!("avx512f") {
                self.invert::<R, true>(packed, work, size, depth, ADJUGATE, &mut det)
            } else {
                self.invert::<R, false>(packed, work, size, depth, ADJUGATE, &mut det)
            }
        };
        if !ADJUGATE {
            if !ok {
                return None;
            }
            det = R::one();
        } else if (!shift.is_multiple_of(2) && n.is_multiple_of(2)) ^ free.is_some() {
            det = R::neg(&det);
        }
        let (_, _, factor, _) = R::residue_view(std::slice::from_ref(&det), &mut []).unwrap();
        let decode = if self.scale == 1 {
            self.reduce(factor[0])
        } else {
            self.reduce(self.reduce(factor[0]))
        };
        let mut result = match a {
            Cow::Borrowed(a) => Matrix::zeros(a.shape),
            Cow::Owned(a) => a,
        };
        self.unpack(packed, &mut result, size, size, depth, decode);
        if let Some(col) = free {
            result.data.swap(col, n - 1);
        }
        if shift != 0 {
            for row in &mut result.data {
                row.rotate_right(shift);
            }
        } else if mix {
            // For det(L) = det(R) = 1, adj(A) = R adj(L A R) L.
            for row in &mut result.data {
                let (cols, last) = row.split_at_mut(n - 1);
                for x in &cols[..count] {
                    R::add_assign(&mut last[0], x);
                }
            }
            if ADJUGATE {
                let (rows, last) = result.data.split_at_mut(n - 1);
                for row in rows {
                    for (x, y) in last[0].iter_mut().zip(row) {
                        R::add_assign(x, y);
                    }
                }
            }
        }
        Some(result)
    }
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

#[target_feature(enable = "avx2")]
fn pack_pairs(left: &mut [u32], right: &mut [u32], p: u32) {
    let tmp = &mut [0u32; 64 * 64];
    let center = |block: &[u32], tmp: &mut [u32]| {
        for (&x, y) in block.iter().zip(tmp) {
            *y = x.wrapping_sub(if x > p / 2 { p } else { 0 });
        }
    };
    for block in left.as_chunks_mut::<{ 64 * 64 }>().0 {
        center(block, tmp);
        for (src, dst) in tmp
            .as_chunks::<256>()
            .0
            .iter()
            .zip(block.as_chunks_mut::<256>().0)
        {
            for (k, group) in dst.as_chunks_mut::<8>().0.iter_mut().enumerate() {
                for (r, pair) in group.as_chunks_mut::<2>().0.iter_mut().enumerate() {
                    let pos = r * 64 + 2 * k;
                    pair.copy_from_slice(&src[pos..pos + 2]);
                }
            }
        }
    }
    for block in right.as_chunks_mut::<{ 64 * 64 }>().0 {
        center(block, tmp);
        for (k, pair) in tmp.as_chunks::<128>().0.iter().enumerate() {
            for (j, stripe) in block.as_chunks_mut::<512>().0.iter_mut().enumerate() {
                // SAFETY: two adjacent rows contribute eight columns each.
                unsafe {
                    let even = _mm256_loadu_si256(pair.as_ptr().add(j * 8).cast());
                    let odd = _mm256_loadu_si256(pair.as_ptr().add(j * 8 + 64).cast());
                    let dst = stripe.as_mut_ptr().add(k * 16);
                    _mm256_storeu_si256(dst.cast(), _mm256_unpacklo_epi32(odd, even));
                    _mm256_storeu_si256(dst.add(8).cast(), _mm256_unpackhi_epi32(odd, even));
                }
            }
        }
    }
}

// In a 64-square leaf, (x0+y1)(x1+y0)-x0*x1-y0*y1 gives two dot-product
// terms. The subtractions depend only on a row or a column of the input.
// SAFETY: AVX2 is available. Both inputs are complete 64-square tiles in
// pack_pairs layout. The output is writable for 64*64 words and disjoint.
#[target_feature(enable = "avx2")]
unsafe fn paired_leaf(a: *const u32, b: *const u32, c: *mut u32, kernel: &Kernel) {
    let p = kernel.modulus;
    let m = _mm256_set1_epi32(p as i32);
    let inv = _mm256_set1_epi32(kernel.inverse as i32);
    let r = ((1u64 << 32) % u64::from(p)) as u32;
    let radix = _mm256_set1_epi32(r as i32);
    let pair = |x| _mm256_mul_epi32(x, _mm256_shuffle_epi32::<0xf5>(x));
    let fold = |x| {
        let lo = _mm256_and_si256(x, _mm256_set1_epi64x(i64::from(u32::MAX)));
        let hi = _mm256_shuffle_epi32::<0xf5>(x);
        _mm256_add_epi64(lo, _mm256_mul_epi32(hi, radix))
    };
    let reduce = |x| {
        _mm256_castsi256_ps(_mm256_add_epi64(
            x,
            _mm256_mul_epi32(_mm256_mul_epi32(x, inv), m),
        ))
    };
    let zero = _mm256_setzero_si256();
    let mut cols = [zero; 32];
    // SAFETY: the caller guarantees the layout, sizes and disjointness above.
    unsafe {
        for j in 0..8 {
            for g in 0..2 {
                for d in 0..2 {
                    let mut sum = zero;
                    for k in 0..16 {
                        let y = b.add(j * 512 + g * 256 + k * 16 + d * 8);
                        sum = _mm256_add_epi64(sum, pair(_mm256_loadu_si256(y.cast())));
                    }
                    cols[j * 4 + g * 2 + d] = sum;
                }
            }
        }
        for i in 0..16 {
            let rows: [[i64; 4]; 2] = std::array::from_fn(|g| {
                let mut sum = zero;
                for k in 0..16 {
                    let x = a.add(i * 256 + g * 128 + k * 8);
                    sum = _mm256_add_epi64(sum, pair(_mm256_loadu_si256(x.cast())));
                }
                std::mem::transmute(_mm256_sub_epi64(zero, sum))
            });
            for j in 0..8 {
                let mut tile = [[zero; 2]; 4];
                for g in 0..2 {
                    for (r, acc) in tile.iter_mut().enumerate() {
                        let x = _mm256_set1_epi64x(rows[g][r]);
                        for (d, z) in acc.iter_mut().enumerate() {
                            let y = cols[j * 4 + g * 2 + d];
                            *z = _mm256_add_epi64(*z, _mm256_sub_epi64(x, y));
                        }
                    }
                    for k in 0..16 {
                        let y: [_; 2] = std::array::from_fn(|d| {
                            _mm256_loadu_si256(b.add(j * 512 + g * 256 + k * 16 + d * 8).cast())
                        });
                        for (r, acc) in tile.iter_mut().enumerate() {
                            let ptr = a.add(i * 256 + g * 128 + k * 8 + r * 2);
                            let x = _mm256_set1_epi64x(ptr.cast::<i64>().read_unaligned());
                            for (z, &y) in acc.iter_mut().zip(&y) {
                                *z = _mm256_add_epi64(*z, pair(_mm256_add_epi32(x, y)));
                            }
                        }
                    }
                    // With P = 2^30, r <= 4*(P-p) and p*(P-p) >= P-1.
                    // At each fold the corrected sum fits i64 since
                    // 8*p^2 + 2^31*r + 2^32 <= 8*P^2 - 8*p*(P-p) + 4*P.
                    // The value reduced below lies strictly between -p and p.
                    for acc in &mut tile {
                        *acc = acc.map(fold);
                    }
                }
                for (r, [lo, hi]) in tile.into_iter().enumerate() {
                    let x = _mm256_castps_si256(_mm256_shuffle_ps::<0xdd>(reduce(lo), reduce(hi)));
                    let x = _mm256_min_epu32(x, _mm256_add_epi32(x, m));
                    _mm256_storeu_si256(c.add(i * 256 + r * 64 + j * 8).cast(), x);
                }
            }
        }
    }
}

// All three ranges are valid for len elements, a multiple of eight. The output may alias either input.
#[inline]
#[target_feature(enable = "avx2")]
unsafe fn combine<const SUB: bool, const CENTER: bool>(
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
                _mm256_sub_epi32(a, b)
            } else {
                _mm256_add_epi32(a, b)
            };
            let v = if CENTER {
                let d = _mm256_abs_epi32(v);
                let large = _mm256_cmpgt_epi32(d, _mm256_srli_epi32::<1>(modulus));
                _mm256_sign_epi32(_mm256_sub_epi32(d, _mm256_and_si256(large, modulus)), v)
            } else if SUB {
                _mm256_min_epu32(v, _mm256_add_epi32(v, modulus))
            } else {
                _mm256_min_epu32(v, _mm256_sub_epi32(v, modulus))
            };
            _mm256_storeu_si256(c.add(i).cast(), v);
        }
    }
}

// SAFETY: AVX2 and, for AVX512, AVX-512F are available. The inputs cover
// the padded shape in recursive block order. The output and scratch are
// disjoint writable regions, separate from the inputs. Scratch holds a third
// of the three matrices' combined length. Leaf dimensions are multiples of
// eight. PAIRS requires 64-square leaves in the centered pack_pairs layout.
#[target_feature(enable = "avx2")]
unsafe fn multiply<const AVX512: bool, const PAIRS: bool>(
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
            if PAIRS {
                paired_leaf(a, b, c, kernel);
            } else if AVX512 {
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
        multiply::<AVX512, PAIRS>(a00, b00, c11, (n, m, p), depth - 1, work, kernel);
        multiply::<AVX512, PAIRS>(a01, b10, c00, (n, m, p), depth - 1, work, kernel);
        combine::<false, false>(c00, c11, c00, n * p, modulus);
        combine::<false, PAIRS>(a10, a11, s, n * m, modulus);
        combine::<true, PAIRS>(b01, b00, t, m * p, modulus);
        multiply::<AVX512, PAIRS>(s, t, c01, (n, m, p), depth - 1, work, kernel);
        combine::<true, PAIRS>(s, a00, s, n * m, modulus);
        combine::<true, PAIRS>(b11, t, t, m * p, modulus);
        multiply::<AVX512, PAIRS>(s, t, c10, (n, m, p), depth - 1, work, kernel);
        combine::<false, false>(c11, c10, c10, n * p, modulus);
        combine::<true, PAIRS>(a01, s, s, n * m, modulus);
        multiply::<AVX512, PAIRS>(s, b11, q, (n, m, p), depth - 1, work, kernel);
        combine::<false, false>(c10, c01, c11, n * p, modulus);
        combine::<false, false>(c11, q, c01, n * p, modulus);
        combine::<true, PAIRS>(t, b10, t, m * p, modulus);
        multiply::<AVX512, PAIRS>(a11, t, q, (n, m, p), depth - 1, work, kernel);
        combine::<true, false>(c10, q, c10, n * p, modulus);
        combine::<true, PAIRS>(a00, a10, s, n * m, modulus);
        combine::<true, PAIRS>(b11, b01, t, m * p, modulus);
        multiply::<AVX512, PAIRS>(s, t, q, (n, m, p), depth - 1, work, kernel);
        combine::<false, false>(c10, q, c10, n * p, modulus);
        combine::<false, false>(c11, q, c11, n * p, modulus);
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

impl Kernel {
    fn reduce(&self, x: u32) -> u32 {
        let q = u64::from(x.wrapping_mul(self.inverse));
        ((q * u64::from(self.modulus) + u64::from(x)) >> 32) as u32
    }

    #[inline(always)]
    fn copy(&self, dst: &mut [u32], src: &[u32], scale: u32) {
        if scale == 1 {
            dst.copy_from_slice(src);
            return;
        }
        let modulus = self.modulus;
        let quotient = ((u64::from(scale) << 32) / u64::from(modulus)) as u32;
        for (dst, &x) in dst.iter_mut().zip(src) {
            let q = ((u64::from(x) * u64::from(quotient)) >> 32) as u32;
            let v = x.wrapping_mul(scale).wrapping_sub(q.wrapping_mul(modulus));
            *dst = v.min(v.wrapping_sub(modulus));
        }
    }

    #[inline]
    #[target_feature(enable = "avx2")]
    fn pack<R, D>(
        &self,
        a: &Matrix<R, D>,
        dst: &mut [u32],
        n: usize,
        m: usize,
        depth: usize,
        scale: u32,
    ) where
        R: SemiRing,
        D: MatrixData<R::T>,
    {
        let (h, w) = (n >> depth, m >> depth);
        for (offset, row, col) in blocks(n, m, depth) {
            let end = (col + w).min(a.shape.1);
            if col >= end {
                continue;
            }
            for i in 0..h.min(a.shape.0.saturating_sub(row)) {
                let source = a.data.row(row + i, a.shape.1);
                let start = offset + i * w;
                let (_, _, src, _) = R::residue_view(source, &mut []).unwrap();
                self.copy(&mut dst[start..start + end - col], &src[col..end], scale);
            }
        }
    }

    #[inline]
    #[target_feature(enable = "avx2")]
    fn unpack<R, D>(
        &self,
        src: &[u32],
        a: &mut Matrix<R, D>,
        n: usize,
        m: usize,
        depth: usize,
        scale: u32,
    ) where
        R: SemiRing,
        D: MatrixData<R::T>,
    {
        let (h, w) = (n >> depth, m >> depth);
        for (offset, row, col) in blocks(n, m, depth) {
            let end = (col + w).min(a.shape.1);
            if col >= end {
                continue;
            }
            for i in 0..h.min(a.shape.0.saturating_sub(row)) {
                let target = a.data.row_mut(row + i, a.shape.1);
                let start = offset + i * w;
                let (_, _, _, dst) = R::residue_view(&[], target).unwrap();
                self.copy(&mut dst[col..end], &src[start..start + end - col], scale);
            }
        }
    }

    // SAFETY: AVX2 and, for AVX512, AVX-512F are available. Both slices
    // cover n*n words, data in recursive block order with the kernel's scale.
    // n is divisible by 8 << depth.
    #[target_feature(enable = "avx2")]
    unsafe fn invert<R, const AVX512: bool>(
        &self,
        data: &mut [u32],
        work: &mut [u32],
        n: usize,
        depth: usize,
        last: bool,
        det: &mut R::T,
    ) -> bool
    where
        R: Field<T: PartialEq, Additive: Invertible, Multiplicative: Invertible>,
    {
        let h = n / 2;
        let len = h * h;
        // Only the trailing chain needs an adjugate on failure. All other
        // children must supply an inverse or let their parent choose new rows.
        let ready = depth > 0 && {
            let mut left_det = R::one();
            let (scratch, backup) = work.split_at_mut(len);
            backup[..len].copy_from_slice(&data[..len]);
            // SAFETY: the first quadrant and scratch both hold an h-square block.
            let regular = unsafe {
                self.invert::<R, AVX512>(
                    &mut data[..len],
                    scratch,
                    h,
                    depth - 1,
                    false,
                    &mut left_det,
                )
            };
            if regular {
                R::mul_assign(det, &left_det);
            } else {
                data[..len].copy_from_slice(&backup[..len]);
            }
            regular
        };
        if !ready {
            let mut block = Matrix::<R>::zeros((n, n));
            self.unpack(data, &mut block, n, n, depth, 1);
            if depth == 0 || n <= 80 {
                let (inv, factor) = block.gauss_jordan::<true>().unwrap();
                let encode = (u64::from(self.scale).pow(2) % u64::from(self.modulus)) as u32;
                self.pack(&inv, data, n, n, depth, encode);
                if !R::is_zero(&factor) {
                    R::mul_assign(det, &factor);
                }
                return !R::is_zero(&factor);
            }
            // For the adjugate, a dependent column can be exchanged
            // with the last one. Two dependencies force all cofactors to zero.
            let width = h + usize::from(last);
            let mut panel = Matrix::<R>::new_with((n, width), |i, j| {
                block[i][if j == h { n - 1 } else { j }].clone()
            });
            let mut swaps = Vec::new();
            let rank = panel.eliminate::<false>(|i, j| swaps.push((i, j))).0;
            if rank < h {
                if last {
                    data.fill(0);
                }
                return false;
            }
            let free = (0..h).find(|&i| R::is_zero(&panel[i][i]));
            for &(i, j) in &swaps {
                block.data.swap(i, j);
            }
            if let Some(col) = free {
                for row in &mut block.data {
                    row.swap(col, n - 1);
                }
            }
            self.pack(&block, data, n, n, depth, 1);
            if !(swaps.len() + usize::from(free.is_some())).is_multiple_of(2) {
                *det = R::neg(det);
            }
            // SAFETY: the permuted block has the same padded dimensions
            // and its leading quadrant now has full rank.
            let regular = unsafe { self.invert::<R, AVX512>(data, work, n, depth, last, det) };
            if regular || last {
                self.unpack(data, &mut block, n, n, depth, 1);
                if let Some(col) = free {
                    block.data.swap(col, n - 1);
                }
                for row in &mut block.data {
                    for &(i, j) in swaps.iter().rev() {
                        row.swap(i, j);
                    }
                }
                self.pack(&block, data, n, n, depth, 1);
            }
            return regular;
        }
        let (a, rest) = data.split_at_mut(len);
        let (b, rest) = rest.split_at_mut(len);
        let (c, d) = rest.split_at_mut(len);
        let regular;
        // SAFETY: each child needs one quadrant of scratch. The trailing
        // recursion preserves U, and all products use the last quadrant.
        unsafe {
            let mul = |x: &[u32], y: &[u32], z: &mut [u32], w: &mut [u32]| {
                multiply::<AVX512, false>(
                    x.as_ptr(),
                    y.as_ptr(),
                    z.as_mut_ptr(),
                    (h, h, h),
                    depth - 1,
                    w.as_mut_ptr(),
                    self,
                );
            };
            let (u, rest) = work.split_at_mut(len);
            let (q, scratch) = rest.split_at_mut(len);
            mul(a, b, u, scratch);
            mul(c, u, q, scratch);
            combine::<true, false>(d.as_ptr(), q.as_ptr(), d.as_mut_ptr(), len, self.modulus);
            regular = self.invert::<R, AVX512>(d, rest, h, depth - 1, last, det);
            if !regular && !last {
                return false;
            }
            let (v, rest) = rest.split_at_mut(len);
            let (q, scratch) = rest.split_at_mut(len);
            mul(c, a, v, scratch);
            mul(u, d, b, scratch);
            mul(d, v, c, scratch);
            mul(b, v, q, scratch);
            // When the Schur complement is singular, det(S) A^-1 vanishes.
            // The other terms use adj(S) and the accumulated determinant of A.
            if regular {
                combine::<false, false>(a.as_ptr(), q.as_ptr(), a.as_mut_ptr(), len, self.modulus);
            } else {
                a.copy_from_slice(q);
            }
        }
        for x in b.iter_mut().chain(c) {
            *x = if *x == 0 { 0 } else { self.modulus - *x };
        }
        regular
    }
}

fn buffer(size: usize, initialized: usize) -> Vec<u32> {
    let mut data = Vec::with_capacity(size);
    if size >= 1 << 20 {
        advise_huge_pages(&mut data);
    }
    data.resize(initialized, 0);
    data
}
