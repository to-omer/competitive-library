use super::{
    ConvolveSteps, MInt, MIntBase, MIntConvert, One, Zero, advise_huge_pages, montgomery::*,
};
#[cfg(target_arch = "x86_64")]
use super::{
    SimdBackend, avx512_supported, mint_fft_convolve::convolve_mint_fft, montgomery_simd,
    simd_backend,
};
use std::{
    marker::PhantomData,
    num::Wrapping,
    ops::{Add, AddAssign, Mul, Neg, SubAssign},
};

pub struct Convolve<M>(PhantomData<fn() -> M>);
pub type Convolve998244353 = Convolve<Modulo998244353>;
/// Raw transforms require each integer coefficient reconstructed by CRT to be below
/// the product of the three NTT moduli. `convolve` splits products exceeding this bound.
pub type MIntConvolve<M> = Convolve<(M, (Modulo167772161, Modulo469762049, Modulo754974721))>;
/// Convolution modulo 2^64. Multiply only freshly transformed operands; reconstruct
/// and transform again before multiplying another factor.
pub type U64Convolve = Convolve<(u64, (Modulo167772161, Modulo469762049, Modulo754974721))>;

impl Montgomery32NttModulus for Modulo167772161 {}
impl Montgomery32NttModulus for Modulo469762049 {}
impl Montgomery32NttModulus for Modulo754974721 {}
impl Montgomery32NttModulus for Modulo998244353 {}

const fn reduce(z: u64, p: u32, r: u32) -> u32 {
    let mut z = ((z + r.wrapping_mul(z as u32) as u64 * p as u64) >> 32) as u32;
    if z >= p {
        z -= p;
    }
    z
}
const fn mod_mul(x: u32, y: u32, p: u32, r: u32) -> u32 {
    reduce(x as u64 * y as u64, p, r)
}
const fn mod_pow(mut x: u32, mut y: u32, p: u32, r: u32, mut z: u32) -> u32 {
    while y > 0 {
        if y & 1 == 1 {
            z = mod_mul(z, x, p, r);
        }
        x = mod_mul(x, x, p, r);
        y >>= 1;
    }
    z
}

pub trait Montgomery32NttModulus: Sized + MontgomeryReduction32 {
    const PRIMITIVE_ROOT: u32 = {
        let mut g = if Self::MOD == 3 { 2u32 } else { 3 };
        loop {
            let mut ok = true;
            let mut d = 1u32;
            while d * d < Self::MOD {
                if (Self::MOD - 1) % d == 0 {
                    let ds = [d, (Self::MOD - 1) / d];
                    let mut i = 0;
                    while i < 2 {
                        ok &= ds[i] == Self::MOD - 1
                            || mod_pow(
                                reduce(g as u64 * Self::N2 as u64, Self::MOD, Self::R),
                                ds[i],
                                Self::MOD,
                                Self::R,
                                Self::N1,
                            ) != Self::N1;
                        i += 1;
                    }
                }
                d += 1;
            }
            if ok {
                break;
            }
            g += 2;
        }
        g
    };
    const RANK: u32 = (Self::MOD - 1).trailing_zeros();
    const INFO: NttInfo = NttInfo::new::<Self>();
}

#[derive(Debug, PartialEq)]
pub struct NttInfo {
    root: [u32; 32],
    inv_root: [u32; 32],
    rate3_packed: [[u32; 8]; 32],
    inv_rate3_packed: [[u32; 8]; 32],
}
impl NttInfo {
    const fn new<M>() -> Self
    where
        M: Montgomery32NttModulus,
    {
        let mut root = [0; 32];
        let mut inv_root = [0; 32];
        let mut rate3_packed = [[0; 8]; 32];
        let mut inv_rate3_packed = [[0; 8]; 32];
        let rank = M::RANK as usize;

        let g = reduce(M::PRIMITIVE_ROOT as u64 * M::N2 as u64, M::MOD, M::R);
        root[rank] = mod_pow(g, (M::MOD - 1) >> rank, M::MOD, M::R, M::N1);
        inv_root[rank] = mod_pow(root[rank], M::MOD - 2, M::MOD, M::R, M::N1);
        let mut i = rank - 1;
        loop {
            root[i] = mod_mul(root[i + 1], root[i + 1], M::MOD, M::R);
            inv_root[i] = mod_mul(inv_root[i + 1], inv_root[i + 1], M::MOD, M::R);
            if i == 0 {
                break;
            }
            i -= 1;
        }

        let (mut i, mut prod, mut inv_prod) = (0, M::N1, M::N1);
        while i + 2 < rank {
            let rate3 = mod_mul(root[i + 3], prod, M::MOD, M::R);
            let rate3_2 = mod_mul(rate3, rate3, M::MOD, M::R);
            let rate3_3 = mod_mul(rate3_2, rate3, M::MOD, M::R);
            let inv_rate3 = mod_mul(inv_root[i + 3], inv_prod, M::MOD, M::R);
            let inv_rate3_2 = mod_mul(inv_rate3, inv_rate3, M::MOD, M::R);
            let inv_rate3_3 = mod_mul(inv_rate3_2, inv_rate3, M::MOD, M::R);
            rate3_packed[i] = [
                rate3.wrapping_mul(M::R),
                rate3,
                rate3_2.wrapping_mul(M::R),
                rate3_2,
                rate3_3.wrapping_mul(M::R),
                rate3_3,
                0,
                0,
            ];
            inv_rate3_packed[i] = [
                inv_rate3.wrapping_mul(M::R),
                inv_rate3,
                inv_rate3_2.wrapping_mul(M::R),
                inv_rate3_2,
                inv_rate3_3.wrapping_mul(M::R),
                inv_rate3_3,
                0,
                0,
            ];
            prod = mod_mul(prod, inv_root[i + 3], M::MOD, M::R);
            inv_prod = mod_mul(inv_prod, root[i + 3], M::MOD, M::R);
            i += 1;
        }

        NttInfo {
            root,
            inv_root,
            rate3_packed,
            inv_rate3_packed,
        }
    }
}

const LAZY_THRESHOLD: u32 = 1 << 30;

#[inline]
fn mul_scalar<M>(x: u32, y: u32) -> u32
where
    M: Montgomery32NttModulus,
{
    if M::MOD < LAZY_THRESHOLD {
        // xy < 4p² < 2^32 p, so the corrected product fits and reduces to < 2p.
        let z = x as u64 * y as u64;
        ((z + M::R.wrapping_mul(z as u32) as u64 * M::MOD as u64) >> 32) as u32
    } else {
        M::mod_mul(x, y)
    }
}

fn scalar_ntt<M, const INVERSE: bool>(values: &mut [MInt<M>], width: usize)
where
    M: Montgomery32NttModulus,
{
    let n = values.len() / width;
    if n <= 1 {
        return;
    }
    let levels = n.trailing_zeros();
    let (imag, rates) = if INVERSE {
        (M::INFO.inv_root[2], &M::INFO.inv_rate3_packed)
    } else {
        (M::INFO.root[2], &M::INFO.rate3_packed)
    };
    // For p < 2^30 use m = 2p. Forward stages leave values below 2m,
    // inverse stages below m. Twiddles are always reduced modulo p.
    let lazy = M::MOD < LAZY_THRESHOLD;
    let m = if lazy { M::MOD * 2 } else { M::MOD };
    let shrink = |x: u32| if x >= m { x - m } else { x };
    let output = |x| if lazy { x } else { shrink(x) };
    let mul = mul_scalar::<M>;
    let radix2 = |values: &mut [MInt<M>]| {
        let (lo, hi) = values.split_at_mut(values.len() / 2);
        for (x, y) in lo.iter_mut().zip(hi) {
            let (a, b) = (x.into_raw(), y.into_raw());
            *x = MInt::new_unchecked(shrink(a + b));
            *y = MInt::new_unchecked(shrink(a + m - b));
        }
    };
    if !INVERSE && levels % 2 == 1 {
        radix2(values);
    }
    for i in 0..levels / 2 {
        let shift = if INVERSE { i } else { levels / 2 - 1 - i };
        let step = width << (2 * shift);
        let (mut w1, mut w2, mut w3) = (M::N1, M::N1, M::N1);
        for (s, block) in values.chunks_exact_mut(4 * step).enumerate() {
            let (lo, hi) = block.split_at_mut(2 * step);
            let (a, b) = lo.split_at_mut(step);
            let (c, d) = hi.split_at_mut(step);
            for (((x, y), z), t) in a.iter_mut().zip(b).zip(c).zip(d) {
                let (a, b, c, d) = (x.into_raw(), y.into_raw(), z.into_raw(), t.into_raw());
                // The two middle indices are swapped on the bit-reversed side.
                let (a, b, c, d) = if INVERSE {
                    (a, c, b, d)
                } else {
                    (shrink(a), mul(b, w1), mul(c, w2), mul(d, w3))
                };
                let ac = shrink(a + c);
                let bd = shrink(b + d);
                let ac_diff = shrink(a + m - c);
                let bd_diff = mul(b + m - d, imag);
                let a = ac + bd;
                let b = ac + m - bd;
                let c = ac_diff + bd_diff;
                let d = ac_diff + m - bd_diff;
                let (a, b, c, d) = if INVERSE {
                    (shrink(a), mul(c, w1), mul(b, w2), mul(d, w3))
                } else {
                    (output(a), output(b), output(c), output(d))
                };
                *x = MInt::new_unchecked(a);
                *y = MInt::new_unchecked(b);
                *z = MInt::new_unchecked(c);
                *t = MInt::new_unchecked(d);
            }
            // Incrementing the bit-reversed exponent changes all three powers.
            let rate = &rates[s.trailing_ones() as usize];
            w1 = M::mod_mul(w1, rate[1]);
            w2 = M::mod_mul(w2, rate[3]);
            w3 = M::mod_mul(w3, rate[5]);
        }
    }
    if INVERSE && levels % 2 == 1 {
        radix2(values);
    }
    if INVERSE {
        // The Montgomery representation of 1/n is 2^32 / n modulo p.
        let scale = MInt::new_unchecked((1u32 << (32 - levels)) % M::MOD);
        for x in values {
            *x *= scale;
        }
    } else if lazy {
        for x in values {
            let a = shrink(x.into_raw());
            *x = MInt::new_unchecked(if a >= M::MOD { a - M::MOD } else { a });
        }
    }
}

fn transform_batch<M, const INVERSE: bool, const SINGLE: bool>(a: &mut [MInt<M>], width: usize)
where
    M: Montgomery32NttModulus,
{
    #[cfg(target_arch = "x86_64")]
    macro_rules! transform {
        ($backend:ident) => {
            // SAFETY: the dispatcher checks the features of the selected kernel.
            unsafe {
                if INVERSE {
                    ntt_simd::$backend::intt_batch::<_, SINGLE>(a, width);
                } else {
                    ntt_simd::$backend::ntt_batch::<_, SINGLE>(a, width);
                }
            }
        };
    }
    #[cfg(target_arch = "x86_64")]
    if is_x86_feature_detected!("avx2") {
        // Both kernels use the AVX2 four-point butterfly.
        if avx512_supported() {
            return transform!(ntt_avx512);
        }
        return transform!(ntt_avx2);
    }
    scalar_ntt::<_, INVERSE>(a, width);
}

#[cfg(target_arch = "x86_64")]
fn use_block_ntt<M>(len: usize) -> bool
where
    M: Montgomery32NttModulus,
{
    assert!(len == 0 || len.is_power_of_two());
    len >= 64 && M::MOD < LAZY_THRESHOLD && is_x86_feature_detected!("avx2")
}

#[cfg(target_arch = "x86_64")]
mod substitution_avx2 {
    use super::{LAZY_THRESHOLD, Montgomery32NttModulus};

    pub fn enabled<M>(len: usize) -> bool
    where
        M: Montgomery32NttModulus,
    {
        len >= 128
            && len.is_power_of_two()
            && M::MOD < LAZY_THRESHOLD
            && is_x86_feature_detected!("avx2")
    }
}

fn pointwise_multiply<M>(f: &mut [MInt<M>], g: &[MInt<M>])
where
    M: Montgomery32NttModulus,
{
    assert!(f.len() <= g.len());
    crate::avx_helper!(
        @dispatch simd_backend, SimdBackend;
        unsafe { ntt_simd::ntt_avx512::pointwise_multiply(f, g) },
        unsafe { ntt_simd::ntt_avx2::pointwise_multiply(f, g) },
        {
            for (f, g) in f.iter_mut().zip(g.iter()) {
                *f *= *g;
            }
        }
    )
}

fn pointwise_multiply_add<M>(sum: &mut [MInt<M>], f: &[MInt<M>], g: &[MInt<M>])
where
    M: Montgomery32NttModulus,
{
    assert!(sum.len() == f.len() && sum.len() == g.len());
    #[cfg(target_arch = "x86_64")]
    if is_x86_feature_detected!("avx2") {
        return unsafe { ntt_simd::ntt_avx2::pointwise_multiply_add(sum, f, g) };
    }
    for ((sum, f), g) in sum.iter_mut().zip(f).zip(g) {
        *sum += *f * *g;
    }
}

#[cfg(target_arch = "x86_64")]
mod ntt_simd;

fn convolve_naive<T>(a: &[T], b: &[T]) -> Vec<T>
where
    T: Copy + Zero + AddAssign<T> + Mul<Output = T>,
{
    if a.is_empty() && b.is_empty() {
        return Vec::new();
    }
    let len = a.len() + b.len() - 1;
    let mut c = vec![T::zero(); len];
    let (a, b) = if a.len() >= b.len() { (a, b) } else { (b, a) };
    // Reverse only when equal page offsets cause load/store aliasing on x86-64.
    let reverse =
        cfg!(target_arch = "x86_64") && (a.as_ptr().addr() ^ c.as_ptr().addr()) & 4095 == 0;
    for (block, a) in a.chunks(1024).enumerate() {
        for (i, &b) in b.iter().enumerate() {
            let start = block * 1024 + i;
            let pairs = a.iter().zip(&mut c[start..start + a.len()]);
            if reverse {
                for (a, c) in pairs.rev() {
                    *c += *a * b;
                }
            } else {
                for (a, c) in pairs {
                    *c += *a * b;
                }
            }
        }
    }
    c
}

#[cold]
fn convolve_large_ntt<M>(a: Vec<MInt<M>>, b: Vec<MInt<M>>) -> Vec<MInt<M>>
where
    M: Montgomery32NttModulus,
{
    let len = a.len() + b.len() - 1;
    let ntt_len = 1usize << M::RANK;
    let block_len = ntt_len / 2;
    let transform = |a: &[MInt<M>]| {
        let mut f = Vec::with_capacity(ntt_len);
        advise_huge_pages(&mut f);
        f.extend_from_slice(a);
        Convolve::<M>::transform_ntt(f, ntt_len)
    };
    let fa: Vec<_> = a.chunks(block_len).map(transform).collect();
    let fb: Vec<_> = b.chunks(block_len).map(transform).collect();
    let mut result = vec![MInt::<M>::zero(); len];
    for diagonal in 0..fa.len() + fb.len() - 1 {
        let mut spectrum = vec![MInt::<M>::zero(); ntt_len];
        let start = diagonal.saturating_sub(fb.len() - 1);
        for (f, g) in fa[start..].iter().zip(fb[..=diagonal - start].iter().rev()) {
            pointwise_multiply_add(&mut spectrum, f, g);
        }
        spectrum = Convolve::<M>::inverse_transform_ntt(spectrum, ntt_len);
        let offset = diagonal * block_len;
        for (result, value) in result[offset..].iter_mut().zip(spectrum) {
            *result += value;
        }
    }
    result
}

impl<M> ConvolveSteps for Convolve<M>
where
    M: Montgomery32NttModulus,
{
    const CYCLIC: bool = true;
    const MAX_CYCLIC_LEN: usize = 1 << M::RANK;

    type T = Vec<MInt<M>>;
    type F = Vec<MInt<M>>;
    fn length(t: &Self::T) -> usize {
        t.len()
    }
    fn transform(mut t: Self::T, len: usize) -> Self::F {
        let size = len.max(1).next_power_of_two();
        #[cfg(target_arch = "x86_64")]
        if use_block_ntt::<M>(size) {
            unsafe { ntt_simd::transform_blocks_avx2(&mut t, size) };
            return t;
        }
        t.resize_with(size, Zero::zero);
        transform_batch::<_, false, true>(&mut t, 1);
        t
    }
    fn inverse_transform(mut f: Self::F, len: usize) -> Self::T {
        #[cfg(target_arch = "x86_64")]
        if use_block_ntt::<M>(f.len()) {
            unsafe { ntt_simd::inverse_transform_blocks_avx2::<_, false, 1>(&mut f, M::N1) };
            f.truncate(len);
            return f;
        }
        transform_batch::<_, true, true>(&mut f, 1);
        f.truncate(len);
        f
    }
    fn inverse_transform_high(f: Self::F, half: usize, end: usize) -> Self::T {
        let mut f = Self::inverse_transform(f, end);
        f.drain(..half);
        f
    }
    fn multiply(f: &mut Self::F, g: &Self::F) {
        Self::multiply_interleaved(f, g, 1);
    }
    fn max_interleaved_width() -> usize {
        #[cfg(target_arch = "x86_64")]
        if is_x86_feature_detected!("avx2") {
            return 32;
        }
        1
    }

    fn transform_interleaved(
        a: &mut [<Self::T as IntoIterator>::Item],
        width: usize,
        inverse: bool,
    ) {
        Self::transform_lanes::<false>(a, width, inverse);
    }

    fn transform_interleaved_negacyclic(
        a: &mut [<Self::T as IntoIterator>::Item],
        width: usize,
        inverse: bool,
    ) {
        Self::transform_lanes::<true>(a, width, inverse);
    }

    fn multiply_interleaved(
        f: &mut [<Self::T as IntoIterator>::Item],
        g: &[<Self::T as IntoIterator>::Item],
        width: usize,
    ) {
        assert_eq!(f.len(), g.len());
        if width == 1 {
            #[cfg(target_arch = "x86_64")]
            if use_block_ntt::<M>(f.len()) {
                return unsafe { ntt_simd::multiply_blocks_avx2(f, Some(g)) };
            }
        }
        pointwise_multiply(f, g);
    }

    #[cfg(target_arch = "x86_64")]
    fn inverse_window(
        q: &Self::T,
        start: usize,
        invert: impl FnOnce(Self::T, usize) -> Self::T,
    ) -> Option<Self::T> {
        let n = (q.len() - 1).next_power_of_two();
        if start == 0 || n > Self::MAX_CYCLIC_LEN / 2 || !use_block_ntt::<M>(n) {
            return None;
        }
        // SAFETY: use_block_ntt checks AVX2, the modulus and the minimum block length.
        Some(unsafe { ntt_simd::inverse_window_avx2(q, start, n, invert) })
    }

    fn recycle(mut f: Self::F) -> Self::T {
        f.clear();
        f
    }
    fn transform_and_square(t: Self::T, len: usize, mut product: Self::T) -> (Self::F, Self::T) {
        let f = Self::transform(t, len);
        product.clone_from(&f);
        Self::multiply(&mut product, &f);
        (f, Self::inverse_transform(product, len))
    }
    fn square(t: Self::T, len: usize) -> Self::T {
        let mut f = Self::transform(t, len);
        #[cfg(target_arch = "x86_64")]
        if use_block_ntt::<M>(f.len()) {
            unsafe { ntt_simd::multiply_blocks_avx2(&mut f, None) };
            return Self::inverse_transform(f, len);
        }
        for x in &mut f {
            *x *= *x;
        }
        Self::inverse_transform(f, len)
    }
    fn convolve(a: Self::T, b: Self::T) -> Self::T {
        Self::convolve_scaled(a, b, M::N1)
    }
    fn convolve_ref(a: &Self::T, b: &Self::T) -> Self::T {
        if Self::use_naive(a.len(), b.len()) {
            convolve_naive(a, b)
        } else {
            Self::convolve(a.clone(), b.clone())
        }
    }
}

impl<M> Convolve<M>
where
    M: Montgomery32NttModulus,
{
    /// Convolves ordinary residues in `0..M::MOD` and returns ordinary residues.
    pub fn convolve_u32(a: Vec<u32>, b: Vec<u32>) -> Vec<u32> {
        // Reading ordinary residues as Montgomery words gives xy/R after multiplication.
        // Multiplying by R in the inverse transform cancels that factor.
        let a = a.into_iter().map(MInt::new_unchecked).collect();
        let b = b.into_iter().map(MInt::new_unchecked).collect();
        Self::convolve_scaled(a, b, M::N2)
            .into_iter()
            .map(MInt::into_raw)
            .collect()
    }

    fn transform_lanes<const NEGACYCLIC: bool>(a: &mut [MInt<M>], width: usize, inverse: bool) {
        #[cfg(target_arch = "x86_64")]
        if use_block_ntt::<M>(a.len()) {
            // A residue modulo x^8 - w also represents eight independent evaluations at w.
            if matches!(width, 1 | 8) {
                return unsafe { ntt_simd::transform_lanes_avx2::<_, NEGACYCLIC, 1>(a, inverse) };
            }
            if width == 32 && a.len() >= 256 {
                return unsafe { ntt_simd::transform_lanes_avx2::<_, NEGACYCLIC, 4>(a, inverse) };
            }
        }
        if inverse {
            transform_batch::<_, true, false>(a, width);
        }
        if NEGACYCLIC {
            let level = (a.len() / width).trailing_zeros() as usize + 1;
            let roots = if inverse {
                &M::INFO.inv_root
            } else {
                &M::INFO.root
            };
            let root = MInt::<M>::new_unchecked(roots[level]);
            let mut phase = MInt::<M>::one();
            for row in a.chunks_exact_mut(width) {
                for a in row {
                    *a *= phase;
                }
                phase *= root;
            }
        }
        if !inverse {
            transform_batch::<_, false, false>(a, width);
        }
    }

    fn use_naive(n: usize, m: usize) -> bool {
        n.min(m) <= 8 || n + m <= 65
    }
    fn convolve_scaled(a: MVec<M>, b: MVec<M>, scale: u32) -> MVec<M> {
        let len = (a.len() + b.len()).saturating_sub(1);
        let degree = len.saturating_sub(1);
        let size = degree.max(1).next_power_of_two();
        let max_size = 1usize << M::RANK;
        #[cfg(target_arch = "x86_64")]
        let max_size = if use_block_ntt::<M>(size) {
            max_size << 3
        } else {
            max_size
        };
        let mut result = if Self::use_naive(a.len(), b.len()) {
            convolve_naive(&a, &b)
        } else if size > max_size {
            convolve_large_ntt(a, b)
        } else {
            // At degree 2^k only the leading term wraps into the constant term.
            let top = (degree == size).then(|| a[a.len() - 1] * b[b.len() - 1]);
            let mut f = Self::transform(a, size);
            let g = Self::transform(b, size);
            Self::multiply(&mut f, &g);
            #[cfg(target_arch = "x86_64")]
            if top.is_none() && use_block_ntt::<M>(size) {
                unsafe { ntt_simd::inverse_transform_blocks_avx2::<_, false, 1>(&mut f, scale) };
                f.truncate(len);
                return f;
            }
            let mut f = Self::inverse_transform(f, len);
            if let Some(top) = top {
                f[0] -= top;
                f.push(top);
            }
            f
        };
        if scale != M::N1 {
            let scale = MInt::new_unchecked(scale);
            for value in &mut result {
                *value *= scale;
            }
        }
        result
    }
}

type MVec<M> = Vec<MInt<M>>;

fn convert_crt_input<M, N1, N2, N3>(t: MVec<M>, capacity: usize) -> (MVec<N1>, MVec<N2>, MVec<N3>)
where
    M: MIntConvert<u32>,
    N1: Montgomery32NttModulus,
    N2: Montgomery32NttModulus,
    N3: Montgomery32NttModulus,
{
    let mut f = (
        MVec::<N1>::with_capacity(capacity),
        MVec::<N2>::with_capacity(capacity),
        MVec::<N3>::with_capacity(capacity),
    );
    advise_huge_pages(&mut f.0);
    advise_huge_pages(&mut f.1);
    advise_huge_pages(&mut f.2);
    let residues = t.iter().map(|&x| -> u32 { x.into() });
    f.0.extend(residues.clone().map(MInt::from));
    f.1.extend(residues.clone().map(MInt::from));
    f.2.extend(residues.map(MInt::from));
    f
}

fn reconstruct_mint_crt<M, N1, N2, N3>(f: (MVec<N1>, MVec<N2>, MVec<N3>)) -> MVec<M>
where
    M: MIntConvert + MIntConvert<u32>,
    N1: Montgomery32NttModulus,
    N2: Montgomery32NttModulus,
    N3: Montgomery32NttModulus,
{
    let t1 = MInt::<N2>::new(N1::get_mod()).inv();
    let m1_3 = MInt::<N3>::new(N1::get_mod());
    let t2 = (m1_3 * MInt::<N3>::new(N2::get_mod())).inv();
    let t3 = m1_3 * t2;
    // Each product has one Montgomery factor and one ordinary residue, so the
    // mixed-radix digits are already unscaled after Montgomery multiplication.
    let t1_raw = MInt::new_unchecked(t1.inner());
    let t2_raw = MInt::new_unchecked(t2.inner());
    let modulus = <M as MIntConvert<u32>>::mod_into() as u64;
    let m1 = N1::get_mod() as u64;
    let m2 = m1 * N2::get_mod() as u64 % modulus;
    let fits_u64 = (N1::get_mod() - 1) as u128
        + (N2::get_mod() - 1) as u128 * m1 as u128
        + (N3::get_mod() - 1) as u128 * m2 as u128
        <= u64::MAX as u128;
    f.0.into_iter()
        .zip(f.1)
        .zip(f.2)
        .map(|((c1, c2), c3)| {
            let d1 = c1.inner();
            let d2 = (c2 * t1_raw - t1 * MInt::new_unchecked(d1 % N2::MOD)).into_raw();
            let x = c3 * t2_raw - t2 * MInt::new_unchecked(d1 % N3::MOD);
            let d3 = (x - t3 * MInt::new_unchecked(d2 % N3::MOD)).into_raw();
            let value = if fits_u64 {
                (d1 as u64 + d2 as u64 * m1 + d3 as u64 * m2) % modulus
            } else {
                ((d1 as u128 + d2 as u128 * m1 as u128 + d3 as u128 * m2 as u128) % modulus as u128)
                    as u64
            };
            MInt::<M>::from(value as u32)
        })
        .collect()
}

impl<M, N1, N2, N3> ConvolveSteps for Convolve<(M, (N1, N2, N3))>
where
    M: MIntConvert + MIntConvert<u32>,
    N1: Montgomery32NttModulus,
    N2: Montgomery32NttModulus,
    N3: Montgomery32NttModulus,
{
    // The transform length must divide p - 1 for each of the three primes.
    const MAX_CYCLIC_LEN: usize =
        1 << ((N1::MOD - 1) | (N2::MOD - 1) | (N3::MOD - 1)).trailing_zeros();

    type T = MVec<M>;
    type F = (MVec<N1>, MVec<N2>, MVec<N3>);
    fn length(t: &Self::T) -> usize {
        t.len()
    }
    fn transform(t: Self::T, len: usize) -> Self::F {
        let npot = len.max(1).next_power_of_two();
        let f = convert_crt_input(t, npot);
        (
            Convolve::<N1>::transform(f.0, npot),
            Convolve::<N2>::transform(f.1, npot),
            Convolve::<N3>::transform(f.2, npot),
        )
    }
    fn inverse_transform(f: Self::F, len: usize) -> Self::T {
        reconstruct_mint_crt((
            Convolve::<N1>::inverse_transform(f.0, len),
            Convolve::<N2>::inverse_transform(f.1, len),
            Convolve::<N3>::inverse_transform(f.2, len),
        ))
    }
    fn inverse_transform_high(f: Self::F, half: usize, end: usize) -> Self::T {
        reconstruct_mint_crt((
            Convolve::<N1>::inverse_transform_high(f.0, half, end),
            Convolve::<N2>::inverse_transform_high(f.1, half, end),
            Convolve::<N3>::inverse_transform_high(f.2, half, end),
        ))
    }
    fn multiply(f: &mut Self::F, g: &Self::F) {
        Convolve::<N1>::multiply(&mut f.0, &g.0);
        Convolve::<N2>::multiply(&mut f.1, &g.1);
        Convolve::<N3>::multiply(&mut f.2, &g.2);
    }
    fn convolve(a: Self::T, b: Self::T) -> Self::T {
        if let Some(c) = short_mint_product(&a, &b) {
            return c;
        }
        #[cfg(target_arch = "x86_64")]
        if is_x86_feature_detected!("avx512f")
            && is_x86_feature_detected!("avx2")
            && is_x86_feature_detected!("fma")
        {
            let modulus = <M as MIntConvert<u32>>::mod_into() as u64;
            let size = (a.len() + b.len() - 1).next_power_of_two();
            // The product of transform length and modulus bounds the magnitude of each digit plane.
            if size <= 1 << 20 && size as u64 * modulus <= 1 << 50 {
                // SAFETY: AVX-512F, AVX2 and FMA are available on this CPU.
                return unsafe { convolve_mint_fft(a, b) };
            }
        }
        convolve_mint_crt::<M, N1, N2, N3>(a, b)
    }
    fn convolve_ref(a: &Self::T, b: &Self::T) -> Self::T {
        short_mint_product(a, b).unwrap_or_else(|| Self::convolve(a.clone(), b.clone()))
    }
}

fn short_mint_product<M>(a: &[MInt<M>], b: &[MInt<M>]) -> Option<MVec<M>>
where
    M: MIntConvert<u32>,
{
    if a.len().min(b.len()) <= 4 {
        return Some(convolve_naive(a, b));
    }
    if a.len() + b.len() > 48 {
        return None;
    }
    let m = <M as MIntConvert<u32>>::mod_into() as u64;
    if m >= 1 << 30 {
        return Some(convolve_naive(a, b));
    }
    // SAFETY: simd_backend checks the features enabled by each version.
    Some(crate::avx_helper!(@dispatch simd_backend, SimdBackend;
        unsafe { short_mint_product_avx512(a, b, m) },
        unsafe { short_mint_product_avx2(a, b, m) },
        short_mint_product_inner(a, b, m)
    ))
}

crate::avx_helper!(@versions short_mint_product_avx512, short_mint_product_avx2;
    <M>(a: &[MInt<M>], b: &[MInt<M>], m: u64) -> MVec<M>
    where
        M: MIntConvert<u32>,
    {
        short_mint_product_inner(a, b, m)
    }
);

#[inline(always)]
fn short_mint_product_inner<M>(a: &[MInt<M>], b: &[MInt<M>], m: u64) -> MVec<M>
where
    M: MIntConvert<u32>,
{
    let mut sum = [0u64; 48];
    let mut row = [0u32; 48];
    for (d, &y) in row.iter_mut().zip(b) {
        *d = y.into();
    }
    let len = a.len() + b.len() - 1;
    // As in a dot product, at most eight new products fit above 2^33 m.
    for (i, &x) in a.iter().enumerate() {
        let x = u32::from(x) as u64;
        for (z, &y) in sum[i..i + b.len()].iter_mut().zip(&row) {
            *z += x * y as u64;
        }
        if (i + 1) % 8 == 0 && i + 1 < a.len() {
            for z in &mut sum[i + 1..len] {
                *z = (*z).min(z.wrapping_sub(m << 33));
            }
        }
    }
    sum[..len]
        .iter()
        .map(|z| MInt::from((z % m) as u32))
        .collect()
}

fn convolve_mint_crt<M, N1, N2, N3>(a: MVec<M>, b: MVec<M>) -> MVec<M>
where
    M: MIntConvert + MIntConvert<u32>,
    N1: Montgomery32NttModulus,
    N2: Montgomery32NttModulus,
    N3: Montgomery32NttModulus,
{
    let modulus = <M as MIntConvert<u32>>::mod_into() as u128;
    let capacity = N1::MOD as u128 * N2::MOD as u128 * N3::MOD as u128;
    let primes = [N1::MOD, N2::MOD, N3::MOD];
    let cofactors = primes.map(|p| (capacity / p as u128) as u64);
    let weights = cofactors.map(|c| c % modulus as u64);
    let correction = ((modulus - capacity % modulus) % modulus) as u64;
    let reciprocals = const {
        [
            (1u64 << 33) / N1::MOD as u64,
            (1u64 << 33) / N2::MOD as u64,
            (1u64 << 33) / N3::MOD as u64,
        ]
    };
    let convolve = |a: &[MInt<M>], b: &[MInt<M>]| {
        let bound = a.len().min(b.len()) as u128 * (modulus - 1).pow(2);
        let mut scratch = Vec::new();
        let x = convolve_mint_residues::<M, N1, N2, N3>(a, b, &mut scratch);
        let y = convolve_mint_residues::<M, N2, N3, N1>(a, b, &mut scratch);
        let z = convolve_mint_residues::<M, N3, N1, N2>(a, b, &mut scratch);
        // The fractional part of Σ y_i/p_i is c/P < 1/2. Truncating the
        // reciprocals subtracts less than Σ p_i/2^33 < 1/2, so rounding is exact.
        let rounded =
            bound <= capacity / 2 && primes.map(u64::from).iter().sum::<u64>() <= u32::MAX as u64;
        #[cfg(target_arch = "x86_64")]
        if rounded && is_x86_feature_detected!("avx2") {
            let residues = [
                x.into_iter().map(MInt::into_raw).collect(),
                y.into_iter().map(MInt::into_raw).collect(),
                z.into_iter().map(MInt::into_raw).collect(),
            ];
            let result = unsafe {
                ntt_simd::reconstruct_mint_avx2(
                    residues,
                    reciprocals,
                    weights,
                    correction,
                    modulus as u64,
                )
            };
            return result.into_iter().map(MInt::<M>::from).collect();
        }
        let values = x
            .into_iter()
            .zip(y)
            .zip(z)
            .map(|((x, y), z)| [x.into_raw(), y.into_raw(), z.into_raw()].map(u64::from));
        if rounded {
            values
                .map(|v| {
                    let fixed: u64 = (0..3).map(|i| v[i] * reciprocals[i]).sum();
                    let q = (fixed + (1 << 32)) >> 33;
                    let low: u64 = (0..3).map(|i| v[i] * weights[i]).sum();
                    MInt::<M>::from(((low + q * correction) % modulus as u64) as u32)
                })
                .collect()
        } else {
            values
                .map(|v| {
                    let sum: u128 = (0..3).map(|i| v[i] as u128 * cofactors[i] as u128).sum();
                    let q = (sum >= capacity) as u128 + (sum >= 2 * capacity) as u128;
                    MInt::<M>::from(((sum - q * capacity) % modulus) as u32)
                })
                .collect()
        }
    };
    if a.len().min(b.len()) as u128 * (modulus - 1).pow(2) < capacity {
        return convolve(&a, &b);
    }
    let block_len = ((capacity - 1) / (modulus - 1).pow(2)) as usize;
    if block_len == 0 {
        return convolve_naive(&a, &b);
    }
    let mut result = vec![MInt::<M>::zero(); a.len() + b.len() - 1];
    for (i, a) in a.chunks(block_len).enumerate() {
        for (j, b) in b.chunks(block_len).enumerate() {
            let product = convolve(a, b);
            for (value, product) in result[(i + j) * block_len..].iter_mut().zip(product) {
                *value += product;
            }
        }
    }
    result
}

fn convolve_mint_residues<M, N, N2, N3>(
    a: &[MInt<M>],
    b: &[MInt<M>],
    scratch: &mut Vec<u32>,
) -> MVec<N>
where
    M: MIntConvert<u32>,
    N: Montgomery32NttModulus,
    N2: Montgomery32NttModulus,
    N3: Montgomery32NttModulus,
{
    // Raw x represents x/R in the Montgomery transform. Scale xy/R by R²/cofactor.
    let scale = const {
        let c = (N2::MOD as u64 * N3::MOD as u64 % N::MOD as u64) as u32;
        let inv = mod_pow(
            mod_mul(c, N::N2, N::MOD, N::R),
            N::MOD - 2,
            N::MOD,
            N::R,
            N::N1,
        );
        mod_mul(inv, N::N2, N::MOD, N::R)
    };
    let encode = |x: &MInt<M>| {
        let x: u32 = (*x).into();
        MInt::<N>::new_unchecked(x % N::MOD)
    };
    #[cfg(target_arch = "x86_64")]
    let size = (a.len() + b.len() - 1).next_power_of_two();
    #[cfg(target_arch = "x86_64")]
    if use_block_ntt::<N>(size) && size / 8 <= 1usize << N::RANK {
        // SAFETY: the transform fits the prime's rank after the eight-coefficient leaves.
        return unsafe { ntt_simd::convolve_scaled_blocks(a, b, size, encode, scale, scratch) };
    }
    let _ = scratch;
    Convolve::<N>::convolve_scaled(
        a.iter().map(encode).collect(),
        b.iter().map(encode).collect(),
        scale,
    )
}

impl<N1, N2, N3> ConvolveSteps for Convolve<(u64, (N1, N2, N3))>
where
    N1: Montgomery32NttModulus,
    N2: Montgomery32NttModulus,
    N3: Montgomery32NttModulus,
{
    type T = Vec<u64>;
    type F = ([MVec<N1>; 3], [MVec<N2>; 3], [MVec<N3>; 3]);

    fn length(t: &Self::T) -> usize {
        t.len()
    }

    fn transform(t: Self::T, len: usize) -> Self::F {
        let npot = len.max(1).next_power_of_two();
        assert!(npot <= 1usize << N1::RANK.min(N2::RANK).min(N3::RANK));
        // The 22-bit fallback needs room for three limb products per coefficient.
        assert!(
            3 * npot as u128 * ((1u128 << 22) - 1).pow(2)
                < N1::MOD as u128 * N2::MOD as u128 * N3::MOD as u128
        );
        let bits = if 2 * npot as u128 * (u32::MAX as u128).pow(2)
            < N1::MOD as u128 * N2::MOD as u128 * N3::MOD as u128
        {
            32
        } else {
            22
        };
        let parts = if bits == 32 && t.iter().all(|&value| value <= u32::MAX as u64) {
            1
        } else {
            64usize.div_ceil(bits)
        };
        fn split<M: Montgomery32NttModulus>(
            t: &[u64],
            len: usize,
            bits: usize,
            parts: usize,
        ) -> [MVec<M>; 3] {
            std::array::from_fn(|part| {
                if part >= parts {
                    return Vec::new();
                }
                Convolve::<M>::transform(
                    t.iter()
                        .map(|&t| MInt::from((t >> (part * bits)) & ((1u64 << bits) - 1)))
                        .collect(),
                    len,
                )
            })
        }
        (
            split(&t, npot, bits, parts),
            split(&t, npot, bits, parts),
            split(&t, npot, bits, parts),
        )
    }

    fn inverse_transform(f: Self::F, len: usize) -> Self::T {
        let bits = if f.0[2].is_empty() { 32 } else { 22 };
        let t1 = MInt::<N2>::new(N1::get_mod()).inv();
        let m1 = N1::get_mod() as u64;
        let m1_3 = MInt::<N3>::new(N1::get_mod());
        let t2 = (m1_3 * MInt::<N3>::new(N2::get_mod())).inv();
        let m2 = m1 * N2::get_mod() as u64;
        let mut result = vec![0u64; len.min(f.0[0].len())];
        for (part, ((f1, f2), f3)) in f.0.into_iter().zip(f.1).zip(f.2).enumerate() {
            if f1.is_empty() {
                continue;
            }
            for (value, ((c1, c2), c3)) in result.iter_mut().zip(
                Convolve::<N1>::inverse_transform(f1, len)
                    .into_iter()
                    .zip(Convolve::<N2>::inverse_transform(f2, len))
                    .zip(Convolve::<N3>::inverse_transform(f3, len)),
            ) {
                let d1 = c1.inner();
                let d2 = ((c2 - MInt::<N2>::from(d1)) * t1).inner();
                let x = MInt::<N3>::new(d1) + MInt::<N3>::new(d2) * m1_3;
                let d3 = ((c3 - x) * t2).inner();
                let limb = (d1 as u64)
                    .wrapping_add((d2 as u64).wrapping_mul(m1))
                    .wrapping_add((d3 as u64).wrapping_mul(m2));
                *value = value.wrapping_add(limb << (part * bits));
            }
        }
        result
    }

    fn multiply(f: &mut Self::F, g: &Self::F) {
        fn multiply<M: Montgomery32NttModulus>(f: &mut [MVec<M>; 3], g: &[MVec<M>; 3]) {
            assert_eq!(f[0].len(), g[0].len());
            if f[1].is_empty() || g[1].is_empty() {
                if f[1].is_empty() && !g[1].is_empty() {
                    f[1] = f[0].clone();
                    Convolve::<M>::multiply(&mut f[1], &g[1]);
                } else if !f[1].is_empty() {
                    Convolve::<M>::multiply(&mut f[1], &g[0]);
                }
                Convolve::<M>::multiply(&mut f[0], &g[0]);
                return;
            }
            #[cfg(target_arch = "x86_64")]
            if use_block_ntt::<M>(f[0].len()) {
                for part in (1..if f[2].is_empty() { 2 } else { 3 }).rev() {
                    let mut sum = f[0].clone();
                    Convolve::<M>::multiply(&mut sum, &g[part]);
                    for left in 1..=part {
                        let mut product = f[left].clone();
                        Convolve::<M>::multiply(&mut product, &g[part - left]);
                        for (value, product) in sum.iter_mut().zip(product) {
                            *value += product;
                        }
                    }
                    f[part] = sum;
                }
                Convolve::<M>::multiply(&mut f[0], &g[0]);
                return;
            }
            if f[2].is_empty() {
                for i in 0..f[0].len() {
                    f[1][i] = f[0][i] * g[1][i] + f[1][i] * g[0][i];
                    f[0][i] *= g[0][i];
                }
                return;
            }
            for i in 0..f[0].len() {
                f[2][i] = f[0][i] * g[2][i] + f[1][i] * g[1][i] + f[2][i] * g[0][i];
                f[1][i] = f[0][i] * g[1][i] + f[1][i] * g[0][i];
                f[0][i] *= g[0][i];
            }
        }
        multiply(&mut f.0, &g.0);
        multiply(&mut f.1, &g.1);
        multiply(&mut f.2, &g.2);
    }

    fn square(t: Self::T, len: usize) -> Self::T {
        let mut f = Self::transform(t, len);
        let g = f.clone();
        Self::multiply(&mut f, &g);
        Self::inverse_transform(f, len)
    }

    fn convolve(a: Self::T, b: Self::T) -> Self::T {
        const DIRECT_LIMIT: usize = 64;
        let max_len = Self::length(&a).max(Self::length(&b));
        let min_len = Self::length(&a).min(Self::length(&b));
        if min_len <= DIRECT_LIMIT {
            let a: Vec<_> = a.into_iter().map(Wrapping).collect();
            let b: Vec<_> = b.into_iter().map(Wrapping).collect();
            return convolve_naive(&a, &b).into_iter().map(|x| x.0).collect();
        }
        let len = (Self::length(&a) + Self::length(&b)).saturating_sub(1);
        let block_len = if min_len >= 1 << 20 {
            1 << 20
        } else {
            (min_len.next_power_of_two() * 8).min(1 << 21) - min_len + 1
        };
        if max_len <= block_len {
            return unsafe { convolve_u64_block(&a, &b) };
        }
        let mut result = vec![0u64; len];
        for (i, a) in a.chunks(block_len).enumerate() {
            for (j, b) in b.chunks(block_len).enumerate() {
                if a.len().min(b.len()) <= DIRECT_LIMIT {
                    for (x, &a) in a.iter().enumerate() {
                        for (y, &b) in b.iter().enumerate() {
                            let value = &mut result[(i + j) * block_len + x + y];
                            *value = value.wrapping_add(a.wrapping_mul(b));
                        }
                    }
                    continue;
                }
                let product = unsafe { convolve_u64_block(a, b) };
                for (value, product) in result[(i + j) * block_len..].iter_mut().zip(product) {
                    *value = value.wrapping_add(product);
                }
            }
        }
        result
    }
}

// The transform size must be a power of two in 64..=2^21 on the SIMD path.
unsafe fn convolve_u64_block(a: &[u64], b: &[u64]) -> Vec<u64> {
    #[cfg(target_arch = "x86_64")]
    if is_x86_feature_detected!("avx2") {
        return unsafe { ntt_simd::convolve_u64_avx2(a, b) };
    }
    let len = a.len() + b.len() - 1;
    let mut f = U64Convolve::transform(a.to_vec(), len);
    U64Convolve::multiply(&mut f, &U64Convolve::transform(b.to_vec(), len));
    U64Convolve::inverse_transform(f, len)
}

pub trait NttReuse: ConvolveSteps {
    const MULTIPLE: bool = true;

    /// Generator of a prime field with 32-bit modulus for bit-reversed NTT evaluations.
    const PRIMITIVE_ROOT: Option<usize> = None;

    /// Transform at both n and 2n for a power of two n and at most n input coefficients.
    fn transform_pair(t: Self::T, n: usize, _scratch: Self::T) -> (Self::F, Self::F)
    where
        Self::T: Clone,
    {
        (Self::transform(t.clone(), n), Self::transform(t, n * 2))
    }

    /// Transforms coefficients into the usual NTT frequency order.
    fn transform_ntt(t: Self::T, len: usize) -> Self::F {
        Self::transform(t, len)
    }

    /// Inverts a value produced by `transform_ntt`.
    fn inverse_transform_ntt(f: Self::F, len: usize) -> Self::T {
        Self::inverse_transform(f, len)
    }

    /// Extends a value produced by `transform_ntt` to twice its length.
    /// If `monic`, the input represents a monic degree-`n` polynomial modulo
    /// `x^n - 1`, where `n` is the transform length.
    fn ntt_doubling(f: Self::F, monic: bool) -> Self::F;

    /// Extracts the even coefficients of `a(x) * b(-x)` in the usual NTT frequency order.
    fn even_mul_normal_neg(f: &Self::F, g: &Self::F) -> Self::F;

    /// Extracts the odd coefficients of `a(x) * b(-x)` in the usual NTT frequency order.
    fn odd_mul_normal_neg(f: &Self::F, g: &Self::F) -> Self::F;

    /// Whether halving a length-2n pair uses the convolution representation.
    fn use_block_halving(_n: usize) -> bool {
        false
    }

    /// Double a spectrum in the representation selected by `use_block_halving`.
    fn double_halved(f: Self::F) -> Self::F {
        Self::ntt_doubling(f, false)
    }

    /// Extract the even or odd part of a quotient, reusing roots across steps.
    fn rational_halver() -> impl FnMut(Self::F, Self::F, bool) -> (Self::F, Self::F) {
        |p, q, odd| {
            let numerator = if odd {
                Self::odd_mul_normal_neg(&p, &q)
            } else {
                Self::even_mul_normal_neg(&p, &q)
            };
            (numerator, Self::even_mul_normal_neg(&q, &q))
        }
    }

    /// Multiplies a usual NTT transform by the corresponding prefix of another one.
    fn multiply_prefix(f: &mut Self::F, g: &Self::F);

    /// Adds the pointwise product of two usual NTT transforms to `sum`.
    fn multiply_add(sum: &mut Self::F, f: &Self::F, g: &Self::F);

    /// Maximum number of products that can be summed before reconstruction.
    /// Both factors must transform canonical coefficients at the supplied transform's length,
    /// and each cyclic product must itself be reconstructible.
    fn max_product_sum_count(_f: &Self::F) -> usize {
        if Self::MULTIPLE { 1 } else { usize::MAX }
    }

    /// Evaluate a nonempty polynomial at a r^i for count > 0 and invertible r.
    fn multipoint_evaluation_geometric(
        data: Self::T,
        a: <Self::T as IntoIterator>::Item,
        r: <Self::T as IntoIterator>::Item,
        count: usize,
    ) -> Self::T
    where
        Self::T: IntoIterator;

    /// Apply a saved norm differential, or its transpose, at the given block width.
    fn power_projection_step<const TRANSPOSE: bool>(
        v: Self::T,
        p: &Self::F,
        q: &Self::F,
        width: usize,
    ) -> Self::T;

    /// Starting with `p = 1 - f(y)/y`, eliminates the signs of the input variable
    /// until `1 - p = (y / f_inv(y))^r` modulo `y^precision`, where `r` is the
    /// next power of two. The input has between one and `precision` coefficients.
    /// Optionally save the pairs that `power_projection_step` applies in order
    /// at block widths 1, 2, 4, ..., and the final, short block transforms in
    /// order of increasing block width. When both are requested, one pair may
    /// cover every level and the final norm may be skipped, returning None.
    fn reversion_norms(
        p: Self::T,
        precision: usize,
        layers: Option<&mut Vec<(Self::F, Self::F)>>,
        blocks: Option<&mut Vec<Vec<Self::F>>>,
    ) -> Option<Self::T>;

    /// Writes a two-term dot product per row at interleaving width one.
    /// All slices must have equal length, zero or a power of two.
    /// Unlike `multiply_add`, this accepts the block residues returned by
    /// `transform_interleaved`.
    /// Available when `max_interleaved_width()` is positive.
    fn multiply_pairs<const K: usize>(
        _pair: [&[<Self::T as IntoIterator>::Item]; 2],
        _matrix: [[&[<Self::T as IntoIterator>::Item]; 2]; K],
        _out: [&mut [<Self::T as IntoIterator>::Item]; K],
    ) where
        Self::T: IntoIterator,
    {
        unreachable!()
    }

    /// Returns the dot product of two pairs produced by `transform` at the same length.
    /// Handles block residues, including each component of a CRT transform.
    /// For `transform_ntt` use `multiply_add` instead. Returns `None` if unsupported
    /// or two products cannot be reconstructed together.
    fn try_dot_product(_a: [&Self::F; 2], _b: [&Self::F; 2]) -> Option<Self::F> {
        None
    }
}

fn chirp_seeds<M>(
    mut value: MInt<M>,
    mut step: MInt<M>,
    ratio: MInt<M>,
) -> ([MInt<M>; 32], [MInt<M>; 32], MInt<M>)
where
    M: MIntBase,
{
    let values = std::array::from_fn(|_| {
        let x = value;
        value *= step;
        step *= ratio;
        x
    });
    let stride = ratio.pow(32);
    value /= values[0];
    let jumps = std::array::from_fn(|_| {
        let x = value;
        value *= stride;
        x
    });
    (values, jumps, stride.pow(32))
}

fn chirp<M>(
    len: usize,
    (mut values, mut jumps, stride): ([MInt<M>; 32], [MInt<M>; 32], MInt<M>),
    mut emit: impl FnMut(usize, &[MInt<M>; 32]),
) where
    M: MIntBase,
{
    for i in (0..len).step_by(32) {
        emit(i, &values);
        for j in 0..32 {
            values[j] *= jumps[j];
            jumps[j] *= stride;
        }
    }
}

// Multiply by the diagonal weights and step^i ratio^binom(i,2). With a kernel,
// put the weighted chirp there and multiply the data by the weights alone.
#[allow(dead_code)] // Only the FormalPowerSeries snippet uses this.
#[inline(always)]
pub fn apply_chirp<M>(
    data: &mut [MInt<M>],
    weights: &mut [MInt<M>],
    kernel: &mut [MInt<M>],
    step: MInt<M>,
    ratio: MInt<M>,
) where
    M: MIntConvert<usize>,
{
    #[cfg_attr(not(target_arch = "x86_64"), allow(unused_mut))]
    let (mut values, mut jumps, stride) = chirp_seeds(MInt::one(), step, ratio);
    #[cfg(not(target_arch = "x86_64"))]
    let start = 0;
    #[cfg(target_arch = "x86_64")]
    let start = if data.len() >= 32
        && M::mod_into() < 1 << 30
        && is_x86_feature_detected!("avx2")
        && let Some(words) = M::montgomery_words(data)
    {
        let mut jump = [stride];
        // SAFETY: AVX2 is available. Only full groups of 32 are processed here.
        unsafe {
            ntt_simd::apply_chirp_avx2(
                words,
                M::montgomery_words(weights).unwrap(),
                M::montgomery_words(kernel).unwrap(),
                M::montgomery_words(&mut values)
                    .unwrap()
                    .try_into()
                    .unwrap(),
                M::montgomery_words(&mut jumps)
                    .unwrap()
                    .first_chunk()
                    .unwrap(),
                M::montgomery_words(&mut jump).unwrap()[0],
                M::mod_into() as u32,
            );
        }
        data.len() / 32 * 32
    } else {
        0
    };
    chirp(data.len() - start, (values, jumps, stride), |i, v| {
        let i = start + i;
        for (j, ((a, b), v)) in data[i..].iter_mut().zip(&weights[i..]).zip(v).enumerate() {
            if kernel.is_empty() {
                *a *= *b * v;
            } else {
                kernel[i + j] = *b * v;
                *a *= b;
            }
        }
    });
}

fn geometric_evaluation<C, M>(
    mut f: Vec<MInt<M>>,
    a: MInt<M>,
    r: MInt<M>,
    count: usize,
) -> Vec<MInt<M>>
where
    C: ConvolveSteps<T = Vec<MInt<M>>>,
    M: MIntBase,
{
    // ij = binom(i,2) + binom(-j,2) - binom(i-j,2).
    let n = f.len();
    let len = n + count - 1;
    let mut kernel = Vec::with_capacity(len.next_power_of_two());
    let size = n.max(count - 1);
    let inv = r.inv();
    chirp(size, chirp_seeds(MInt::one(), inv, inv), |i, v| {
        kernel.extend_from_slice(&v[..32.min(size - i)])
    });
    if n >= count - 1 {
        kernel.extend_from_within(..count - 1);
    } else {
        kernel.resize(len, MInt::zero());
        kernel.copy_within(..count - 1, n);
    }
    kernel[..n].reverse();
    let multiply = |f: &mut [MInt<M>], first| {
        chirp(f.len(), chirp_seeds(MInt::one(), first, r), |i, v| {
            for (x, y) in f[i..].iter_mut().zip(v) {
                *x *= *y;
            }
        })
    };
    multiply(&mut f, a * r);
    let mut product = C::transform(kernel, len);
    C::multiply(&mut product, &C::transform(f, len));
    let mut result = C::inverse_transform(product, len);
    result.drain(..n - 1);
    multiply(&mut result, MInt::one());
    result
}

fn projection_products<C, M, const TRANSPOSE: bool>(
    mut v: Vec<MInt<M>>,
    p: &C::F,
    q: &C::F,
    width: usize,
) -> (C::F, C::F)
where
    M: MIntBase,
    C: NttReuse<T = Vec<MInt<M>>>,
    C::F: Clone,
{
    let n = v.len();
    let (mut a, mut b) = if TRANSPOSE {
        let a = C::transform(v, 2 * n);
        let b = a.clone();
        (a, b)
    } else {
        let mut reflected = v.clone();
        if C::MULTIPLE {
            for block in reflected.chunks_mut(width).step_by(2) {
                block.fill(MInt::zero());
            }
            for block in v.chunks_mut(width).skip(1).step_by(2) {
                block.fill(MInt::zero());
            }
        } else {
            for block in reflected.chunks_mut(width).step_by(2) {
                for x in block {
                    *x = -*x;
                }
            }
        }
        (C::transform(v, 2 * n), C::transform(reflected, 2 * n))
    };
    C::multiply(&mut a, q);
    C::multiply(&mut b, p);
    (a, b)
}

fn reversion_norms<C, A>(
    mut p: Vec<A>,
    precision: usize,
    mut layers: Option<&mut Vec<(C::F, C::F)>>,
) -> Vec<A>
where
    C: NttReuse<T = Vec<A>>,
    C::F: Clone,
    A: Clone + Zero + One + Add<Output = A> + Neg<Output = A> + AddAssign + SubAssign,
{
    let mut width = 1;
    while width < precision {
        if layers.is_none() && width * 2 >= precision {
            return last_reversion_norm(p, width, precision, |low| C::convolve(low.clone(), low));
        }
        p = reversion_product::<C, A>(p, width, precision, layers.as_deref_mut());
        width *= 2;
    }
    p
}

fn last_reversion_norm<A>(
    mut p: Vec<A>,
    width: usize,
    precision: usize,
    square: impl FnOnce(Vec<A>) -> Vec<A>,
) -> Vec<A>
where
    A: Clone + Zero + AddAssign + SubAssign,
{
    // Only the square of the low block contributes below precision.
    let square = square(p[..width.min(p.len())].to_vec());
    p.resize_with(precision, A::zero);
    for x in &mut p {
        *x += x.clone();
    }
    for (x, y) in p.iter_mut().zip(square) {
        *x -= y;
    }
    p
}

fn reversion_product<C, A>(
    p: Vec<A>,
    width: usize,
    precision: usize,
    layers: Option<&mut Vec<(C::F, C::F)>>,
) -> Vec<A>
where
    C: NttReuse<T = Vec<A>>,
    C::F: Clone,
    A: Clone + Zero + One + Add<Output = A> + Neg<Output = A> + AddAssign + SubAssign,
{
    // For Q(x,y) = y^width + x A(x,y), deg_y A < width, the blocks of
    // Q(±y^width,y)/y^width differ by alternating signs in A.
    let len = 2 * p.len() - 1;
    let mut reflected = p.clone();
    if C::MULTIPLE
        && let Some(layers) = layers
    {
        // Over an arbitrary coefficient ring, 2 need not be invertible. Store
        // 1 + odd(p) and 1 - even(p) so their difference of squares is the norm.
        let mut p = p;
        for (i, (x, y)) in p.iter_mut().zip(&mut reflected).enumerate() {
            if i & width == 0 {
                *x = A::zero();
                *y = -y.clone();
            } else {
                *y = A::zero();
            }
        }
        p[0] = A::one();
        reflected[0] += A::one();
        let mut p = C::transform(p, len);
        let mut q = C::transform(reflected, len);
        layers.push((p.clone(), q.clone()));
        let square = p.clone();
        C::multiply(&mut p, &square);
        let square = q.clone();
        C::multiply(&mut q, &square);
        let mut result = C::inverse_transform(p, len.min(precision));
        for (x, y) in result
            .iter_mut()
            .zip(C::inverse_transform(q, len.min(precision)))
        {
            *x -= y;
        }
        return result;
    }
    for block in reflected.chunks_mut(width).step_by(2) {
        for x in block {
            *x = -x.clone();
        }
    }
    reflected[0] += A::one() + A::one();
    // Odd powers of x cancel. Each remaining block now has width 2*width.
    let Some(layers) = layers else {
        let mut product = C::convolve(p, reflected);
        product.truncate(precision);
        return product;
    };
    let mut p = C::transform(p, len);
    let q = C::transform(reflected, len);
    layers.push((p.clone(), q.clone()));
    C::multiply(&mut p, &q);
    C::inverse_transform(p, len.min(precision))
}

fn odd_factors<M>(n: usize) -> Vec<MInt<M>>
where
    M: Montgomery32NttModulus,
{
    // The right half multiplies the left by one inverse root, giving 1/(2w) in transform order.
    let mut factors = vec![MInt::zero(); n];
    factors[0] = MInt::from(2).inv();
    for k in 0..n.trailing_zeros() {
        let root = MInt::<M>::new_unchecked(M::INFO.inv_root[k as usize + 2]);
        let (left, right) = factors.split_at_mut(1 << k);
        for (x, y) in left.iter().zip(right) {
            *y = *x * root;
        }
    }
    factors
}

fn pair_product<M, const ODD: bool>(a: &[MInt<M>; 2], b: &[MInt<M>; 2]) -> MInt<M>
where
    M: Montgomery32NttModulus,
{
    let x = if M::MOD <= i32::MAX as u32 {
        let left = a[0].into_raw() as u64 * b[1].into_raw() as u64;
        let right = a[1].into_raw() as u64 * b[0].into_raw() as u64;
        // The sum of two products and its Montgomery correction fit in 64 bits.
        M::reduce(if ODD {
            left + (M::MOD as u64).pow(2) - right
        } else {
            left + right
        })
    } else {
        let left = a[0] * b[1];
        let right = a[1] * b[0];
        (if ODD { left - right } else { left + right }).into_raw()
    };
    MInt::new_unchecked(if ODD {
        x
    } else {
        (x >> 1) + (x & 1) * ((M::MOD >> 1) + 1)
    })
}

fn odd_product<M>(f: &[MInt<M>], g: &[MInt<M>]) -> Vec<MInt<M>>
where
    M: Montgomery32NttModulus,
{
    assert_eq!(f.len(), g.len());
    assert!(f.len() >= 2 && f.len().is_power_of_two());
    let mut product = odd_factors::<M>(f.len() / 2);
    for ((value, a), b) in product
        .iter_mut()
        .zip(f.as_chunks::<2>().0)
        .zip(g.as_chunks::<2>().0)
    {
        *value *= pair_product::<M, true>(a, b);
    }
    product
}

fn twist<M>(a: &mut [MInt<M>], monic: bool)
where
    M: Montgomery32NttModulus,
{
    if monic {
        a[0] -= MInt::<M>::from(2);
    }
    let level = a.len().trailing_zeros() as usize + 1;
    #[cfg(target_arch = "x86_64")]
    if a.len() >= 16 && M::MOD <= i32::MAX as u32 {
        match simd_backend() {
            SimdBackend::Avx512 => {
                return unsafe { ntt_simd::ntt_avx512::twist(a, level) };
            }
            SimdBackend::Avx2 => {
                return unsafe { ntt_simd::ntt_avx2::twist(a, level) };
            }
            SimdBackend::Scalar => {}
        }
    }
    let root = MInt::<M>::new_unchecked(M::INFO.root[level]);
    let mut phase = MInt::one();
    for x in a {
        *x *= phase;
        phase *= root;
    }
}

impl<M> NttReuse for Convolve<M>
where
    M: Montgomery32NttModulus,
{
    const MULTIPLE: bool = false;
    const PRIMITIVE_ROOT: Option<usize> = Some(M::PRIMITIVE_ROOT as usize);

    fn transform_pair(t: Self::T, n: usize, mut scratch: Self::T) -> (Self::F, Self::F) {
        assert!(n.is_power_of_two() && t.len() <= n);
        scratch.clear();
        if n < 64 {
            scratch.extend_from_slice(&t);
            return (Self::transform(scratch, n), Self::transform(t, n * 2));
        }
        let full = Self::transform(t, n * 2);
        scratch.extend_from_slice(&full[..n]);
        (scratch, full)
    }

    fn transform_ntt(mut t: Self::T, len: usize) -> Self::F {
        let size = len.max(1).next_power_of_two();
        #[cfg(target_arch = "x86_64")]
        if use_block_ntt::<M>(size) {
            unsafe {
                ntt_simd::transform_blocks_avx2(&mut t, size);
                ntt_simd::finish_blocks::<M, false, false>(&mut t);
            }
            return t;
        }
        t.resize_with(size, Zero::zero);
        transform_batch::<_, false, true>(&mut t, 1);
        t
    }

    fn inverse_transform_ntt(mut f: Self::F, len: usize) -> Self::T {
        #[cfg(target_arch = "x86_64")]
        if use_block_ntt::<M>(f.len()) {
            unsafe {
                ntt_simd::finish_blocks::<M, true, false>(&mut f);
                ntt_simd::inverse_transform_blocks_avx2::<_, false, 1>(&mut f, M::N1);
            }
            f.truncate(len);
            return f;
        }
        transform_batch::<_, true, true>(&mut f, 1);
        f.truncate(len);
        f
    }

    fn ntt_doubling(mut f: Self::F, monic: bool) -> Self::F {
        let n = f.len();
        f.extend_from_within(..);
        let upper = &mut f[n..];
        #[cfg(target_arch = "x86_64")]
        if use_block_ntt::<M>(n) {
            // SAFETY: use_block_ntt checks the length, modulus and AVX2.
            unsafe { ntt_simd::double_blocks_avx2(upper, monic) };
            return f;
        }
        transform_batch::<_, true, true>(upper, 1);
        twist(upper, monic);
        transform_batch::<_, false, true>(upper, 1);
        f
    }

    fn even_mul_normal_neg(f: &Self::F, g: &Self::F) -> Self::F {
        assert_eq!(f.len(), g.len());
        assert!(f.len().is_power_of_two());
        assert!(f.len() >= 2);
        if std::ptr::eq(f, g) {
            return f.as_chunks::<2>().0.iter().map(|a| a[0] * a[1]).collect();
        }
        f.as_chunks::<2>()
            .0
            .iter()
            .zip(g.as_chunks::<2>().0)
            .map(|(a, b)| pair_product::<M, false>(a, b))
            .collect()
    }

    fn odd_mul_normal_neg(f: &Self::F, g: &Self::F) -> Self::F {
        odd_product(f, g)
    }

    #[cfg(target_arch = "x86_64")]
    fn use_block_halving(n: usize) -> bool {
        use_block_ntt::<M>(n)
    }

    fn double_halved(mut f: Self::F) -> Self::F {
        let n = f.len();
        if !Self::use_block_halving(n) {
            return Self::ntt_doubling(f, false);
        }
        f.extend_from_within(..);
        Self::transform_interleaved(&mut f[n..], 1, true);
        Self::transform_interleaved_negacyclic(&mut f[n..], 1, false);
        f
    }

    fn rational_halver() -> impl FnMut(Self::F, Self::F, bool) -> (Self::F, Self::F) {
        #[cfg(target_arch = "x86_64")]
        let mut roots = Vec::new();
        move |p, q, odd| {
            assert!(p.len() == q.len() && p.len() >= 2 && p.len().is_power_of_two());
            #[cfg(target_arch = "x86_64")]
            if Self::use_block_halving(p.len() / 2) {
                // SAFETY: both blocks are equally sized and the half length, modulus
                // and AVX2 feature were checked by use_block_halving.
                return unsafe { ntt_simd::halve_blocks_avx2::<_, true>(p, q, odd, &mut roots) };
            }
            let numerator = if odd {
                Self::odd_mul_normal_neg(&p, &q)
            } else {
                Self::even_mul_normal_neg(&p, &q)
            };
            (numerator, Self::even_mul_normal_neg(&q, &q))
        }
    }

    fn multiply_prefix(f: &mut Self::F, g: &Self::F) {
        pointwise_multiply(f, g);
    }

    fn multiply_add(sum: &mut Self::F, f: &Self::F, g: &Self::F) {
        pointwise_multiply_add(sum, f, g);
    }

    fn multipoint_evaluation_geometric(
        data: Self::T,
        a: <Self::T as IntoIterator>::Item,
        r: <Self::T as IntoIterator>::Item,
        count: usize,
    ) -> Self::T {
        #[cfg(target_arch = "x86_64")]
        {
            let size = (data.len() + count - 1).next_power_of_two();
            let half = size / 2;
            if size.ilog2().is_multiple_of(2)
                && half >= data.len().max(count)
                && size <= Self::MAX_CYCLIC_LEN
                && use_block_ntt::<M>(half)
            {
                // SAFETY: use_block_ntt checked AVX2 and the modulus.
                return unsafe { ntt_simd::geometric_avx2(data, a, r, count, half) };
            }
        }
        geometric_evaluation::<Self, _>(data, a, r, count)
    }

    fn power_projection_step<const TRANSPOSE: bool>(
        v: Self::T,
        p: &Self::F,
        q: &Self::F,
        width: usize,
    ) -> Self::T {
        let n = v.len();
        #[cfg(target_arch = "x86_64")]
        if q.is_empty() && substitution_avx2::enabled::<M>(n) {
            // SAFETY: enabled checks AVX2, the length and the modulus.
            return unsafe {
                ntt_simd::substitution_avx2::<M, TRANSPOSE, false, false>(v, Some(p), 0)
            };
        }
        let (mut a, b) = projection_products::<Self, _, TRANSPOSE>(v, p, q, width);
        assert!(a.len() == b.len() && width.is_power_of_two());
        if !TRANSPOSE {
            for (x, y) in a.iter_mut().zip(b) {
                *x += y;
            }
            return Self::inverse_transform(a, n);
        }
        #[cfg(target_arch = "x86_64")]
        if use_block_ntt::<M>(a.len()) && (8..=n / 8).contains(&width) {
            // SAFETY: both buffers have the checked block length, and the
            // reflection joins at a radix-four stage below the final butterfly.
            let mut b = b;
            unsafe {
                ntt_simd::inverse_pair_avx2::<M, false, 1, true, false>(
                    &mut a,
                    M::N1,
                    &mut b,
                    width,
                )
            };
            a.truncate(n);
            return a;
        }
        let mut v = Self::inverse_transform(a, n);
        for (i, (x, y)) in v.iter_mut().zip(Self::inverse_transform(b, n)).enumerate() {
            if i & width == 0 {
                *x += y;
            } else {
                *x -= y;
            }
        }
        v
    }

    fn reversion_norms(
        mut p: Self::T,
        precision: usize,
        mut layers: Option<&mut Vec<(Self::F, Self::F)>>,
        mut save_blocks: Option<&mut Vec<Vec<Self::F>>>,
    ) -> Option<Self::T> {
        let n = precision.next_power_of_two();
        if n > 1usize << M::RANK {
            return Some(reversion_norms::<Self, _>(p, precision, layers));
        }
        #[cfg(target_arch = "x86_64")]
        if p.len() == precision
            && save_blocks.is_some()
            && let Some(saved) = &mut layers
            && substitution_avx2::enabled::<M>(precision)
        {
            // SAFETY: enabled checks AVX2, the length and the modulus.
            let table = unsafe { ntt_simd::substitution_avx2::<M, false, true, true>(p, None, 0) };
            saved.push((table, Vec::new()));
            return None;
        }
        let mut width = 1;
        let direct = precision.div_ceil(16);
        while width < direct {
            // Join the row transform only when the packed product needs the full length.
            // At precision 2^k+1 its last coefficient can still be handled separately.
            #[cfg(target_arch = "x86_64")]
            if width <= 16
                && p.len() > n / 2
                && layers.is_none()
                && save_blocks.is_none()
                && !(precision - 1).is_power_of_two()
                && substitution_avx2::enabled::<M>(n)
            {
                p.resize(n, MInt::zero());
                let first = width.ilog2() as usize;
                // SAFETY: enabled checks AVX2, the length and the modulus.
                let mut result =
                    unsafe { ntt_simd::substitution_avx2::<M, false, true, false>(p, None, first) };
                result.truncate(precision);
                return Some(result);
            }
            #[cfg(target_arch = "x86_64")]
            if p.len() == precision && use_block_ntt::<M>(2 * (precision - 1).next_power_of_two()) {
                let half = (precision - 1).next_power_of_two();
                let used = precision.min(half);
                p.resize(2 * half, MInt::zero());
                let mut q = vec![MInt::zero(); p.len()];
                while width < direct {
                    p[used..half].fill(MInt::zero());
                    // At precision 2^k+1 only the last coefficient sees the extra input.
                    let extra = if precision > half {
                        let cross = (MInt::one() - p[0]) * p[half];
                        cross + cross
                    } else {
                        MInt::zero()
                    };
                    // Both buffers have 2*half elements. For width > 8 the
                    // reflected transform forks below the zero-padded first stages.
                    unsafe {
                        ntt_simd::reversion_product_avx2(
                            &mut p,
                            &mut q,
                            used,
                            width,
                            &mut |p, q| {
                                if let Some(saved) = &mut layers {
                                    saved.push((p.clone(), q.clone()));
                                }
                            },
                        )
                    };
                    if precision > half {
                        p[half] += extra;
                    }
                    width *= 2;
                }
                p.truncate(precision);
                break;
            }
            p = reversion_product::<Self, _>(p, width, precision, layers.as_deref_mut());
            width *= 2;
        }
        if save_blocks.is_some() {
            p.resize(precision, MInt::zero());
        }
        while width < precision {
            if width * 2 >= precision && save_blocks.is_none() {
                return Some(last_reversion_norm(p, width, precision, |low| {
                    Self::square(low, 2 * width)
                }));
            }
            let mut end = precision;
            let last = precision - 1;
            if save_blocks.is_none() && p.len() == precision && last.is_multiple_of(2 * width) {
                // For a one-term tail only the constant terms of the blocks contribute.
                // Products carrying from the preceding odd block cancel by reflection.
                let mut tail = p[last] + p[last];
                for i in (0..=last).step_by(width) {
                    let term = p[i] * p[last - i];
                    if i & width == 0 {
                        tail -= term;
                    } else {
                        tail += term;
                    }
                }
                p[last] = tail;
                end = last;
            }
            let blocks = (end - 1) / (2 * width) * 2 + 1;
            let mut spectra: Vec<_> = p
                .chunks(width)
                .take(blocks)
                .map(|v| {
                    let mut row = Vec::with_capacity(2 * width);
                    row.extend_from_slice(v);
                    Self::transform(row, 2 * width)
                })
                .collect();
            // The norm doubles the degree. For short inputs, higher blocks are still zero.
            p.resize(precision.min(2 * p.len() - 1), MInt::zero());
            let size = end.min(p.len());
            let p = &mut p[..size];
            for v in p.iter_mut() {
                *v += *v;
            }
            let mut product = Vec::new();
            for (j, out) in p.chunks_mut(2 * width).enumerate() {
                let mut sum = spectra[j].clone();
                Self::multiply(&mut sum, &spectra[j]);
                // Only pairs of block indices adding to 2*j survive reflection.
                for i in (2 * j + 1).saturating_sub(spectra.len())..j {
                    product.clone_from(&spectra[i]);
                    Self::multiply(&mut product, &spectra[2 * j - i]);
                    for (v, &t) in sum.iter_mut().zip(&product) {
                        if (i ^ j) & 1 == 0 {
                            *v += t + t;
                        } else {
                            *v -= t + t;
                        }
                    }
                }
                let sum = Self::inverse_transform(sum, 2 * width);
                for (v, t) in out.iter_mut().zip(sum) {
                    if j & 1 == 0 {
                        *v -= t;
                    } else {
                        *v += t;
                    }
                }
            }
            if let Some(saved) = &mut save_blocks {
                for (i, row) in spectra.iter_mut().enumerate() {
                    #[cfg(target_arch = "x86_64")]
                    if use_block_ntt::<M>(row.len()) {
                        // SAFETY: transform produced a full array of eight-coefficient residues.
                        unsafe { ntt_simd::finish_blocks::<M, false, false>(row) };
                    }
                    if i % 2 == 0 {
                        for x in row {
                            *x = -*x;
                        }
                    }
                }
                saved.push(spectra);
            }
            width *= 2;
        }
        Some(p)
    }

    fn multiply_pairs<const K: usize>(
        pair: [&[<Self::T as IntoIterator>::Item]; 2],
        matrix: [[&[<Self::T as IntoIterator>::Item]; 2]; K],
        out: [&mut [<Self::T as IntoIterator>::Item]; K],
    ) {
        let n = pair[0].len();
        assert_eq!(pair[1].len(), n);
        assert!(matrix.iter().flatten().all(|x| x.len() == n) && out.iter().all(|x| x.len() == n));
        #[cfg(target_arch = "x86_64")]
        if use_block_ntt::<M>(n) {
            // SAFETY: all slices have the checked block length, p < 2^30 and AVX2 is available.
            unsafe {
                ntt_simd::multiply_pairs_avx2(pair, matrix, out);
            }
            return;
        }
        let [x, y] = pair;
        for ([a, b], z) in matrix.into_iter().zip(out) {
            for i in 0..n {
                z[i] = a[i] * x[i] + b[i] * y[i];
            }
        }
    }

    fn try_dot_product(a: [&Self::F; 2], b: [&Self::F; 2]) -> Option<Self::F> {
        let mut sum = vec![MInt::zero(); a[0].len()];
        Self::multiply_pairs([a[0], a[1]], [[b[0], b[1]]], [&mut sum]);
        Some(sum)
    }
}

impl<M, N1, N2, N3> NttReuse for Convolve<(M, (N1, N2, N3))>
where
    M: MIntConvert + MIntConvert<u32>,
    N1: Montgomery32NttModulus,
    N2: Montgomery32NttModulus,
    N3: Montgomery32NttModulus,
{
    fn max_product_sum_count(f: &Self::F) -> usize {
        let modulus = <M as MIntConvert<u32>>::mod_into() as u128;
        if modulus == 1 {
            return usize::MAX;
        }
        let capacity = N1::MOD as u128 * N2::MOD as u128 * N3::MOD as u128;
        ((capacity - 1) / ((modulus - 1) * (modulus - 1)) / f.0.len() as u128)
            .clamp(1, usize::MAX as u128) as usize
    }

    fn transform_ntt(t: Self::T, len: usize) -> Self::F {
        let npot = len.max(1).next_power_of_two();
        let f = convert_crt_input(t, npot);
        (
            Convolve::<N1>::transform_ntt(f.0, npot),
            Convolve::<N2>::transform_ntt(f.1, npot),
            Convolve::<N3>::transform_ntt(f.2, npot),
        )
    }

    fn inverse_transform_ntt(f: Self::F, len: usize) -> Self::T {
        reconstruct_mint_crt((
            Convolve::<N1>::inverse_transform_ntt(f.0, len),
            Convolve::<N2>::inverse_transform_ntt(f.1, len),
            Convolve::<N3>::inverse_transform_ntt(f.2, len),
        ))
    }

    fn ntt_doubling(f: Self::F, monic: bool) -> Self::F {
        if monic {
            let n = f.0.len();
            let mut coefficients = Self::inverse_transform_ntt(f, n);
            coefficients[0] -= MInt::<M>::one();
            coefficients.push(MInt::<M>::one());
            Self::transform_ntt(coefficients, n * 2)
        } else {
            (
                Convolve::<N1>::ntt_doubling(f.0, false),
                Convolve::<N2>::ntt_doubling(f.1, false),
                Convolve::<N3>::ntt_doubling(f.2, false),
            )
        }
    }

    fn even_mul_normal_neg(f: &Self::F, g: &Self::F) -> Self::F {
        fn even_mul_normal_neg_corrected<M>(f: &[MInt<M>], g: &[MInt<M>], m: u32) -> Vec<MInt<M>>
        where
            M: Montgomery32NttModulus,
        {
            let n = f.len();
            assert_eq!(f.len(), g.len());
            assert!(f.len().is_power_of_two());
            assert!(f.len() >= 2);
            let inv2 = MInt::<M>::from(2).inv();
            let u = MInt::<M>::new(m) * MInt::<M>::from(n as u32);
            let n = f.len() / 2;
            (0..n)
                .map(|i| {
                    (f[i << 1]
                        * if i == 0 {
                            g[i << 1 | 1] + u
                        } else {
                            g[i << 1 | 1]
                        }
                        + f[i << 1 | 1] * g[i << 1])
                        * inv2
                })
                .collect()
        }

        let m = M::mod_into();
        (
            even_mul_normal_neg_corrected(&f.0, &g.0, m),
            even_mul_normal_neg_corrected(&f.1, &g.1, m),
            even_mul_normal_neg_corrected(&f.2, &g.2, m),
        )
    }

    fn odd_mul_normal_neg(f: &Self::F, g: &Self::F) -> Self::F {
        fn odd_mul_normal_neg_corrected<M>(f: &[MInt<M>], g: &[MInt<M>], m: u32) -> Vec<MInt<M>>
        where
            M: Montgomery32NttModulus,
        {
            let mut h = odd_product(f, g);
            let u = MInt::<M>::new(m) * MInt::<M>::from((f.len() / 2) as u32);
            h[0] += f[0] * u;
            h
        }

        let m = M::mod_into();
        (
            odd_mul_normal_neg_corrected(&f.0, &g.0, m),
            odd_mul_normal_neg_corrected(&f.1, &g.1, m),
            odd_mul_normal_neg_corrected(&f.2, &g.2, m),
        )
    }

    fn multiply_prefix(f: &mut Self::F, g: &Self::F) {
        Convolve::<N1>::multiply_prefix(&mut f.0, &g.0);
        Convolve::<N2>::multiply_prefix(&mut f.1, &g.1);
        Convolve::<N3>::multiply_prefix(&mut f.2, &g.2);
    }

    fn multiply_add(sum: &mut Self::F, f: &Self::F, g: &Self::F) {
        Convolve::<N1>::multiply_add(&mut sum.0, &f.0, &g.0);
        Convolve::<N2>::multiply_add(&mut sum.1, &f.1, &g.1);
        Convolve::<N3>::multiply_add(&mut sum.2, &f.2, &g.2);
    }

    fn multipoint_evaluation_geometric(
        data: Self::T,
        a: <Self::T as IntoIterator>::Item,
        r: <Self::T as IntoIterator>::Item,
        count: usize,
    ) -> Self::T {
        geometric_evaluation::<Self, _>(data, a, r, count)
    }

    fn power_projection_step<const TRANSPOSE: bool>(
        v: Self::T,
        p: &Self::F,
        q: &Self::F,
        width: usize,
    ) -> Self::T {
        let n = v.len();
        let (a, b) = projection_products::<Self, _, TRANSPOSE>(v, p, q, width);
        let mut v = Self::inverse_transform(a, n);
        for (i, (x, y)) in v.iter_mut().zip(Self::inverse_transform(b, n)).enumerate() {
            if !TRANSPOSE {
                *x += y;
            } else if i & width == 0 {
                *x = y;
            }
        }
        v
    }

    fn reversion_norms(
        p: Self::T,
        precision: usize,
        layers: Option<&mut Vec<(Self::F, Self::F)>>,
        _: Option<&mut Vec<Vec<Self::F>>>,
    ) -> Option<Self::T> {
        Some(reversion_norms::<Self, _>(p, precision, layers))
    }

    fn try_dot_product([a, c]: [&Self::F; 2], [b, d]: [&Self::F; 2]) -> Option<Self::F> {
        if Self::max_product_sum_count(a) < 2 {
            return None;
        }
        Some((
            Convolve::<N1>::try_dot_product([&a.0, &c.0], [&b.0, &d.0])?,
            Convolve::<N2>::try_dot_product([&a.1, &c.1], [&b.1, &d.1])?,
            Convolve::<N3>::try_dot_product([&a.2, &c.2], [&b.2, &d.2])?,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::num::{mint_basic::Modulo1000000009, montgomery::MInt998244353};
    use crate::tools::{
        Xorshift,
        testutil::{exhaustive_sequences, sample_usize},
    };

    enum Modulo1073479681 {}
    impl MontgomeryReduction32 for Modulo1073479681 {
        const MOD: u32 = 1073479681;
    }
    impl Montgomery32NttModulus for Modulo1073479681 {}

    enum Modulo2013265921 {}
    impl MontgomeryReduction32 for Modulo2013265921 {
        const MOD: u32 = 2013265921;
    }
    impl Montgomery32NttModulus for Modulo2013265921 {
        const PRIMITIVE_ROOT: u32 = 31;
    }

    #[test]
    fn test_ntt_batch() {
        fn check<M: Montgomery32NttModulus>() {
            let mut rng = Xorshift::default();
            for log_n in 0..=8 {
                let n = 1 << log_n;
                for width in 1..=64 {
                    let input: Vec<MInt<M>> = rng.random_iter(..).take(n * width).collect();
                    let mut expected = input.clone();
                    scalar_ntt::<_, false>(&mut expected, width);

                    let mut actual = input.clone();
                    transform_batch::<_, false, false>(&mut actual, width);
                    assert_eq!(actual, expected);
                    transform_batch::<_, true, false>(&mut actual, width);
                    assert_eq!(actual, input);

                    #[cfg(target_arch = "x86_64")]
                    if is_x86_feature_detected!("avx2") {
                        let mut actual = input.clone();
                        unsafe { ntt_simd::ntt_avx2::ntt_batch::<_, false>(&mut actual, width) };
                        assert_eq!(actual, expected);
                        unsafe { ntt_simd::ntt_avx2::intt_batch::<_, false>(&mut actual, width) };
                        assert_eq!(actual, input);
                    }

                    #[cfg(target_arch = "x86_64")]
                    if is_x86_feature_detected!("avx2") && avx512_supported() {
                        let mut actual = input.clone();
                        unsafe { ntt_simd::ntt_avx512::ntt_batch::<_, false>(&mut actual, width) };
                        assert_eq!(actual, expected);
                        unsafe { ntt_simd::ntt_avx512::intt_batch::<_, false>(&mut actual, width) };
                        assert_eq!(actual, input);
                    }
                }
                for len in [0, n / 2, n / 2 + 1, n, n + 1] {
                    let input: Vec<MInt<M>> = rng.random_iter(..).take(len).collect();
                    let actual = Convolve::<M>::transform_ntt(input.clone(), n);
                    let mut expected = input.clone();
                    expected.resize_with(n, Zero::zero);
                    scalar_ntt::<_, false>(&mut expected, 1);
                    assert_eq!(actual, expected);
                    assert_eq!(
                        Convolve::<M>::inverse_transform_ntt(actual, len.min(n)),
                        input[..len.min(n)]
                    );
                }
            }
        }

        check::<Modulo998244353>();
        check::<Modulo2013265921>();
    }

    #[test]
    fn test_convolve_naive() {
        let mut rng = Xorshift::default();
        for case in 0..1030 {
            let (n, m) = if case < 1000 {
                (rng.random(0..=60), rng.random(0..=60))
            } else {
                (
                    (case / 3 % 3 + 1) * 1024 + case % 3 - 1,
                    rng.random(0..=if case < 1015 { 64 } else { 1025 }),
                )
            };
            let a: Vec<u32> = rng.random_iter(0u32..1000).take(n).collect();
            let b: Vec<u32> = rng.random_iter(0u32..1000).take(m).collect();
            let mut c = vec![0u32; (n + m).saturating_sub(1)];
            for i in 0..n {
                for j in 0..m {
                    c[i + j] += a[i] * b[j];
                }
            }
            assert_eq!(c, convolve_naive(&a, &b));
            assert_eq!(c, convolve_naive(&b, &a));
        }
    }

    #[test]
    fn test_ntt998244353() {
        let mut rng = Xorshift::default();
        let sizes = sample_usize(&mut rng, 5, 0..=513, 0);
        let mut lengths: Vec<_> = sizes
            .iter()
            .flat_map(|&n| sizes.iter().map(move |&m| (n, m)))
            .collect();
        lengths.extend((0..1000).map(|_| {
            if rng.random(0..100) == 0 {
                let w = rng.random(6..=8);
                ((1usize << w) + 1usize, (1usize << w) + 1usize)
            } else {
                let n = rng.random(0..=5);
                let m = rng.random(0..=5);
                (
                    if n == 5 { rng.random(70..=120) } else { n },
                    if m == 5 { rng.random(70..=120) } else { m },
                )
            }
        }));
        for half in [32, 64, 128, 256, 512, 1024] {
            lengths.extend([
                (0, half),
                (half - 1, half),
                (half, half),
                (half + 1, half - 1),
                (half + 1, half + 1),
                (2 * half, 1),
            ]);
        }
        for (n, m) in lengths {
            let a: Vec<MInt998244353> = rng.random_iter(..).take(n).collect();
            let mut b: Vec<MInt998244353> = rng.random_iter(..).take(m).collect();
            if n == m && (n.is_power_of_two() || rng.random(0..2) == 0) {
                b = a.clone();
            }

            let mut c = vec![MInt998244353::zero(); (n + m).saturating_sub(1)];
            for i in 0..n {
                for j in 0..m {
                    c[i + j] += a[i] * b[j];
                }
            }
            let len = c.len().max(n).max(m);
            let mut f = Convolve998244353::transform(a.clone(), len);
            assert_eq!(Convolve998244353::inverse_transform(f.clone(), n), a);
            let g = Convolve998244353::transform(b.clone(), len);
            Convolve998244353::multiply(&mut f, &g);
            assert_eq!(Convolve998244353::inverse_transform(f, c.len()), c);
            if a == b {
                assert_eq!(Convolve998244353::square(a.clone(), c.len()), c);
            }
            assert_eq!(c, Convolve998244353::convolve(a.clone(), b.clone()));
            let raw = Convolve998244353::convolve_u32(
                a.iter().copied().map(MInt::inner).collect(),
                b.iter().copied().map(MInt::inner).collect(),
            );
            assert!(raw.into_iter().eq(c.iter().copied().map(MInt::inner)));
            let size = (n + m).max(1).next_power_of_two();
            let mut a = a;
            a.resize(size, -MInt998244353::one());
            b.resize(size, -MInt998244353::one());
            a.truncate(n);
            b.truncate(m);
            assert_eq!(c, Convolve998244353::convolve(a, b));
        }
        assert_eq!(NttInfo::new::<Modulo998244353>(), Modulo998244353::INFO);
    }

    #[test]
    fn test_convolve_large_ntt() {
        enum Modulo17 {}
        impl MontgomeryReduction32 for Modulo17 {
            const MOD: u32 = 17;
        }
        impl Montgomery32NttModulus for Modulo17 {}
        enum Modulo97 {}
        impl MontgomeryReduction32 for Modulo97 {
            const MOD: u32 = 97;
        }
        impl Montgomery32NttModulus for Modulo97 {
            const PRIMITIVE_ROOT: u32 = 5;
        }
        enum Modulo193 {}
        impl MontgomeryReduction32 for Modulo193 {
            const MOD: u32 = 193;
        }
        impl Montgomery32NttModulus for Modulo193 {
            const PRIMITIVE_ROOT: u32 = 5;
        }

        fn check<M: Montgomery32NttModulus>() {
            let mut rng = Xorshift::default();
            for multiplier in [1, 2, 4, 8, 16] {
                let cap = multiplier << M::RANK;
                for _ in 0..40 {
                    let len = rng.random(cap / 2..=cap + 2);
                    let n = rng.random(0..=len);
                    let m = len - n;
                    let a: Vec<MInt<M>> = rng
                        .random_iter(0u32..M::MOD)
                        .take(n)
                        .map(MInt::from)
                        .collect();
                    let b = if rng.gen_bool(0.25) {
                        a.clone()
                    } else {
                        rng.random_iter(0u32..M::MOD)
                            .take(m)
                            .map(MInt::from)
                            .collect()
                    };
                    let expected = convolve_naive(&a, &b);
                    let raw = Convolve::<M>::convolve_u32(
                        a.iter().copied().map(MInt::inner).collect(),
                        b.iter().copied().map(MInt::inner).collect(),
                    );
                    assert!(
                        raw.into_iter()
                            .eq(expected.iter().copied().map(MInt::inner))
                    );
                    assert_eq!(expected, Convolve::<M>::convolve(a, b));
                }
            }
        }
        check::<Modulo17>();
        check::<Modulo97>();
        check::<Modulo193>();
    }

    #[cfg(target_arch = "x86_64")]
    #[test]
    fn test_block_transform() {
        if !is_x86_feature_detected!("avx2") {
            return;
        }
        fn check<M>()
        where
            M: Montgomery32NttModulus,
        {
            let mut rng = Xorshift::default();
            for log_n in 3..=7 {
                let blocks = 1usize << log_n;
                let size = blocks * 8;
                for n in [0, size / 2 - 1, size / 2, size / 2 + 1, size] {
                    for pattern in 0..4 {
                        let a: Vec<_> = (0..n)
                            .map(|i| {
                                MInt::<M>::new_unchecked(match pattern {
                                    0 => 0,
                                    1 => M::MOD - 1,
                                    2 => {
                                        if i % 2 == 0 {
                                            0
                                        } else {
                                            M::MOD - 1
                                        }
                                    }
                                    _ => rng.random(0..M::MOD),
                                })
                            })
                            .collect();
                        let root =
                            MInt::<M>::new(M::PRIMITIVE_ROOT).pow((M::MOD as usize - 1) >> log_n);
                        let mut expected = vec![MInt::<M>::zero(); size];
                        for (block, out) in expected.chunks_mut(8).enumerate() {
                            let w = root.pow(block.reverse_bits() >> (usize::BITS - log_n as u32));
                            let mut weight = MInt::<M>::one();
                            for chunk in a.chunks(8) {
                                for (&x, y) in chunk.iter().zip(&mut *out) {
                                    *y += x * weight;
                                }
                                weight *= w;
                            }
                        }
                        let f = Convolve::<M>::transform(a.clone(), size);
                        assert_eq!(f, expected);
                        let mut a = a;
                        a.resize(size, MInt::<M>::zero());
                        assert_eq!(Convolve::<M>::inverse_transform(f, size), a);
                    }
                }
            }
        }
        check::<Modulo998244353>();
        check::<Modulo1073479681>();
    }

    #[cfg(target_arch = "x86_64")]
    #[test]
    fn test_block_multiply() {
        if !is_x86_feature_detected!("avx2") {
            return;
        }
        fn check<M>()
        where
            M: Montgomery32NttModulus,
        {
            let mut rng = Xorshift::default();
            for log_n in 3..=7 {
                let n = 1usize << log_n;
                for pattern in 0..4 {
                    let mut input = || {
                        (0..n * 8)
                            .map(|i| {
                                MInt::<M>::new_unchecked(match pattern {
                                    0 => 0,
                                    1 => M::MOD - 1,
                                    2 => {
                                        if i % 2 == 0 {
                                            0
                                        } else {
                                            M::MOD - 1
                                        }
                                    }
                                    _ => rng.random(0..M::MOD),
                                })
                            })
                            .collect::<Vec<_>>()
                    };
                    let mut f = input();
                    let mut g = input();
                    for _ in 0..4 {
                        let mut expected = vec![MInt::<M>::zero(); n * 8];
                        let root = MInt::<M>::new_unchecked(M::INFO.root[log_n as usize]);
                        for (block, ((a, b), c)) in f
                            .as_chunks::<8>()
                            .0
                            .iter()
                            .zip(g.as_chunks::<8>().0)
                            .zip(expected.as_chunks_mut::<8>().0)
                            .enumerate()
                        {
                            let weight = root.pow(block.reverse_bits() >> (usize::BITS - log_n));
                            for (i, &a) in a.iter().enumerate() {
                                for (j, &b) in b.iter().enumerate() {
                                    c[(i + j) % 8] +=
                                        a * b * if i + j < 8 { MInt::<M>::one() } else { weight };
                                }
                            }
                        }
                        if f == g {
                            let mut square = f.clone();
                            unsafe { ntt_simd::multiply_blocks_avx2(&mut square, None) };
                            assert_eq!(square, expected);
                        }
                        let mut sum = vec![MInt::<M>::zero(); n * 8];
                        Convolve::<M>::multiply_pairs([&f, &g], [[&g, &f]], [&mut sum]);
                        for (x, &y) in sum.iter().zip(&expected) {
                            assert_eq!(*x, y + y);
                        }
                        Convolve::<M>::multiply(&mut f, &g);
                        assert_eq!(f, expected);
                        g.clone_from(&f);
                    }
                }
            }
        }

        check::<Modulo998244353>();
        check::<Modulo1073479681>();
    }

    #[test]
    fn test_convolve3() {
        use crate::num::mint_basic::{DynModuloU32, Modulo2};

        fn check<M: MIntConvert<u32> + MIntBase<Inner = u32>>() {
            let modulus = M::get_mod();
            let mut rng = Xorshift::default();
            for case in 0..1000 {
                let n = rng.random(0..=5);
                let n = if case == 0 {
                    rng.random(8192..=12288)
                } else if n == 5 {
                    rng.random(5..=600)
                } else {
                    n
                };
                let m = rng.random(0..=5);
                let m = if case == 0 {
                    rng.random(257..=512)
                } else if m == 5 {
                    rng.random(5..=600)
                } else {
                    m
                };
                let a: Vec<u32> = rng.random_iter(0..modulus).take(n).collect();
                let b: Vec<u32> = rng.random_iter(0..modulus).take(m).collect();
                let mut expected = vec![0u128; (n + m).saturating_sub(1)];
                for (i, &a) in a.iter().enumerate() {
                    for (j, &b) in b.iter().enumerate() {
                        expected[i + j] += a as u128 * b as u128;
                    }
                }
                let expected: Vec<_> = expected
                    .into_iter()
                    .map(|x| (x % modulus as u128) as u32)
                    .collect();
                let actual = MIntConvolve::<M>::convolve(
                    a.into_iter().map(MInt::from).collect(),
                    b.into_iter().map(MInt::from).collect(),
                );
                assert_eq!(
                    actual.into_iter().map(u32::from).collect::<Vec<_>>(),
                    expected
                );
            }
        }
        check::<Modulo1000000009>();
        check::<Modulo2>();
        let mut rng = Xorshift::default();
        for modulus in [1, u32::MAX]
            .into_iter()
            .chain(rng.random_iter(1..).take(8))
        {
            DynModuloU32::set_mod(modulus);
            check::<DynModuloU32>();
        }
        enum Modulo<const M: u32> {}
        impl<const M: u32> MontgomeryReduction32 for Modulo<M> {
            const MOD: u32 = M;
        }
        impl<const M: u32> Montgomery32NttModulus for Modulo<M> {}
        for modulus in [1499, u32::MAX] {
            DynModuloU32::set_mod(modulus);
            for _ in 0..40 {
                let n = rng.random(250..400);
                let m = rng.random(250..400);
                let a: Vec<u32> = rng.random_iter(modulus - 9..modulus).take(n).collect();
                let b: Vec<u32> = rng.random_iter(modulus - 9..modulus).take(m).collect();
                let mut expected = vec![0u128; n + m - 1];
                for (i, &a) in a.iter().enumerate() {
                    for (j, &b) in b.iter().enumerate() {
                        expected[i + j] += a as u128 * b as u128;
                    }
                }
                let actual =
                    convolve_mint_crt::<DynModuloU32, Modulo<257>, Modulo<769>, Modulo<3329>>(
                        a.into_iter().map(MInt::from).collect(),
                        b.into_iter().map(MInt::from).collect(),
                    );
                assert_eq!(actual.len(), expected.len());
                for (actual, expected) in actual.into_iter().zip(expected) {
                    assert_eq!(u32::from(actual), (expected % modulus as u128) as u32);
                }
            }
        }
        DynModuloU32::set_mod(1_000_000_007);
    }

    #[test]
    fn test_convolve3_large_coefficients() {
        use crate::num::mint_basic::{DynMIntU32, DynModuloU32};
        for modulus in [1_073_741_789, 2_147_483_647] {
            DynModuloU32::set_mod(modulus);
            for n in 4..=44 {
                let m = 48 - n;
                let a = vec![-DynMIntU32::one(); n];
                let b = vec![-DynMIntU32::one(); m];
                let actual = MIntConvolve::<DynModuloU32>::convolve_ref(&a, &b);
                assert_eq!(actual.len(), n + m - 1);
                for (i, x) in actual.into_iter().enumerate() {
                    let count = (i + 1).min(n).min(m).min(n + m - 1 - i);
                    assert_eq!(x, DynMIntU32::from(count));
                }
            }
        }
        let mut rng = Xorshift::default();
        for _ in 0..3 {
            let modulus = u32::MAX - rng.random(0u32..65536);
            DynModuloU32::set_mod(modulus);
            let n = (1 << 18) - rng.random(0usize..1024);
            let m = (1 << 18) - rng.random(0usize..1024);
            let x = modulus / 2 - rng.random(32700u32..32800);
            let y = modulus / 2 - rng.random(32700u32..32800);
            let actual = MIntConvolve::<DynModuloU32>::convolve(
                vec![DynMIntU32::from(x); n],
                vec![DynMIntU32::from(y); m],
            );
            assert_eq!(actual.len(), n + m - 1);
            for (i, actual) in actual.into_iter().enumerate() {
                let count = (i + 1).min(n).min(m).min(n + m - 1 - i);
                let expected = (count as u128 * x as u128 * y as u128 % modulus as u128) as u32;
                assert_eq!(u32::from(actual), expected);
            }
        }
        for (modulus, log_n) in [(1_000_000_007, 19), (u32::MAX, 17)] {
            DynModuloU32::set_mod(modulus);
            let n = (1 << log_n) - rng.random(0usize..1024);
            let m = rng.random(n / 2..=n);
            let a: Vec<u32> = rng.random_iter(0..modulus).take(n).collect();
            let y = rng.random(1..modulus);
            let actual = MIntConvolve::<DynModuloU32>::convolve(
                a.iter().copied().map(DynMIntU32::from).collect(),
                vec![DynMIntU32::from(y); m],
            );
            assert_eq!(actual.len(), n + m - 1);
            let mut sum = 0u128;
            for (i, actual) in actual.into_iter().enumerate() {
                if i < n {
                    sum += a[i] as u128;
                }
                if i >= m && i - m < n {
                    sum -= a[i - m] as u128;
                }
                assert_eq!(
                    u32::from(actual),
                    (sum * y as u128 % modulus as u128) as u32
                );
            }
        }
        DynModuloU32::set_mod(1_000_000_007);
    }

    #[test]
    fn test_convolve_u64() {
        enum Modulo97 {}
        impl MontgomeryReduction32 for Modulo97 {
            const MOD: u32 = 97;
        }
        impl Montgomery32NttModulus for Modulo97 {}
        type SmallCrt = Convolve<(u64, (Modulo998244353, Modulo469762049, Modulo97))>;
        let expected_convolve = |a: &[u64], b: &[u64]| {
            let (n, m) = (a.len(), b.len());
            let mut c = vec![0u64; (n + m).saturating_sub(1)];
            for (i, &x) in a.iter().enumerate() {
                for (j, &y) in b.iter().enumerate() {
                    c[i + j] = c[i + j].wrapping_add(x.wrapping_mul(y));
                }
            }
            c
        };
        let check = |a: Vec<u64>, b: Vec<u64>| {
            let n = a.len();
            let c = expected_convolve(&a, &b);
            let mut f = U64Convolve::transform(a.clone(), c.len());
            let g = U64Convolve::transform(b.clone(), c.len());
            U64Convolve::multiply(&mut f, &g);
            assert_eq!(U64Convolve::inverse_transform(f, c.len()), c);
            if c.len() <= 32 {
                let mut f = SmallCrt::transform(a.clone(), c.len());
                let g = SmallCrt::transform(b.clone(), c.len());
                SmallCrt::multiply(&mut f, &g);
                assert_eq!(SmallCrt::inverse_transform(f, c.len()), c);
            }
            assert_eq!(U64Convolve::convolve(a.clone(), b), c);
            let f = U64Convolve::transform(a.clone(), n);
            assert_eq!(U64Convolve::inverse_transform(f, n), a);
            let square = expected_convolve(&a, &a);
            assert_eq!(U64Convolve::square(a, square.len()), square);
        };
        let inputs: Vec<_> = exhaustive_sequences([0u64, 1, u64::MAX], 0..=3).collect();
        for a in &inputs {
            for b in &inputs {
                check(a.clone(), b.clone());
            }
        }
        let mut rng = Xorshift::default();
        for &max_a in &[u32::MAX as u64, u64::MAX] {
            for &max_b in &[u32::MAX as u64, u64::MAX] {
                let lengths: [(_, _); 12] =
                    std::array::from_fn(|_| (rng.random(0..=96), rng.random(0..=96)));
                for (n, m) in (0..=5)
                    .flat_map(|n| (0..=5).map(move |m| (n, m)))
                    .chain([(31, 2), (64, 65), (65, 65)])
                    .chain(lengths)
                {
                    check(
                        rng.random_iter(0..=max_a).take(n).collect(),
                        rng.random_iter(0..=max_b).take(m).collect(),
                    );
                }
            }
        }
        let mut limits = vec![0, 1, u32::MAX as u64, u64::MAX];
        let mut limit = 0u64;
        for i in 1..=4 {
            for bits in i * 13 - 1..=i * 13 {
                limits.push((1u64 << bits) - 1);
            }
            limit = (limit << 13) + ((1 << 12) - 1);
            limits.extend(limit - 1..=limit + 1);
        }
        // With a constant left operand, successive prefix coefficients isolate each pair.
        let b: Vec<_> = limits.iter().copied().cycle().take(65).collect();
        for a in limits {
            check(vec![a; 65], b.clone());
        }
        for shift in [12, 15] {
            for alternating in [false, true] {
                let mut operand = || {
                    let x = (rng.rand64() | 1) << shift;
                    (0..65)
                        .map(|i| {
                            if alternating && i & 1 == 1 {
                                x.wrapping_neg()
                            } else {
                                x
                            }
                        })
                        .collect()
                };
                check(operand(), operand());
            }
        }
        // For a short side of 65, one block holds 960. Test direct and transformed tails.
        for (n, m) in [(960, 65), (961, 65), (65, 961), (65, 1025)] {
            let a: Vec<_> = rng.random_iter(..).take(n).collect();
            let b: Vec<_> = rng.random_iter(..).take(m).collect();
            let expected = expected_convolve(&a, &b);
            assert_eq!(U64Convolve::convolve(a, b), expected);
        }
        #[cfg(target_arch = "x86_64")]
        if is_x86_feature_detected!("avx2") {
            // The five fixed primes must reconstruct a block of 2^20 full-width products.
            let n = 1 << 20;
            let product = U64Convolve::convolve(vec![u64::MAX; n], vec![u64::MAX; n]);
            assert_eq!(product.len(), 2 * n - 1);
            for (i, value) in product.into_iter().enumerate() {
                assert_eq!(value, (i + 1).min(2 * n - 1 - i) as u64);
            }
        }
    }

    #[test]
    fn test_ntt_reuse_998244353() {
        let mut rng = Xorshift::default();
        for _ in 0..100 {
            let n: usize = if rng.gen_bool(0.5) {
                rng.random(1..=20)
            } else {
                rng.random(1..=1000)
            };
            let a: Vec<MInt998244353> = rng.random_iter(..).take(n).collect();
            let f = Convolve998244353::transform_ntt(a.clone(), n);

            // doubling
            {
                for constant in [
                    MInt998244353::zero(),
                    MInt998244353::one(),
                    -MInt998244353::one(),
                    a[0],
                ] {
                    let mut cyclic = a.clone();
                    cyclic[0] = constant + MInt998244353::one();
                    let f_monic = Convolve998244353::transform_ntt(cyclic, n);
                    let f_monic = Convolve998244353::ntt_doubling(f_monic, true);
                    let mut monic = a.clone();
                    monic[0] = constant;
                    monic.resize_with(n.next_power_of_two(), Zero::zero);
                    monic.push(MInt998244353::one());
                    assert_eq!(f_monic, Convolve998244353::transform_ntt(monic, n * 2));
                }
                let f_double = Convolve998244353::ntt_doubling(f.clone(), false);
                let mut a = a.clone();
                a.resize_with(n * 2, Zero::zero);
                assert_eq!(f_double, Convolve998244353::transform_ntt(a, n * 2));
            }

            let f = Convolve998244353::transform_ntt(a.clone(), n * 2);
            let b: Vec<MInt998244353> = rng.random_iter(..).take(n).collect();
            let g = Convolve998244353::transform_ntt(b.clone(), n * 2);
            let mut b_neg = b.clone();
            for b in b_neg.iter_mut().skip(1).step_by(2) {
                *b = -*b;
            }

            // even_mul_normal_neg
            {
                let fg_neg = Convolve998244353::even_mul_normal_neg(&f, &g);
                let ab_neg_even: Vec<_> = Convolve998244353::convolve(a.clone(), b_neg.clone())
                    .into_iter()
                    .step_by(2)
                    .collect();
                assert_eq!(fg_neg, Convolve998244353::transform_ntt(ab_neg_even, n));
            }

            // odd_mul_normal_neg
            {
                let fg_neg = Convolve998244353::odd_mul_normal_neg(&f, &g);
                let ab_neg_odd: Vec<_> = Convolve998244353::convolve(a.clone(), b_neg.clone())
                    .into_iter()
                    .skip(1)
                    .step_by(2)
                    .collect();
                assert_eq!(fg_neg, Convolve998244353::transform_ntt(ab_neg_odd, n));
            }
        }
    }

    #[test]
    fn test_ntt_reuse_triple() {
        type M = MInt<Modulo1000000009>;
        let mut rng = Xorshift::default();
        for _ in 0..100 {
            let n: usize = if rng.gen_bool(0.5) {
                rng.random(1..=20)
            } else {
                rng.random(1..=1000)
            };
            let a: Vec<M> = rng.random_iter(..).take(n).collect();
            let f = MIntConvolve::<Modulo1000000009>::transform_ntt(a.clone(), n);

            // doubling
            {
                for constant in [M::zero(), M::one(), -M::one(), a[0]] {
                    let mut cyclic = a.clone();
                    cyclic[0] = constant + M::one();
                    let f_monic = MIntConvolve::<Modulo1000000009>::transform_ntt(cyclic, n);
                    let f_monic = MIntConvolve::<Modulo1000000009>::ntt_doubling(f_monic, true);
                    let mut monic = a.clone();
                    monic[0] = constant;
                    monic.resize_with(n.next_power_of_two(), Zero::zero);
                    monic.push(M::one());
                    assert_eq!(
                        f_monic,
                        MIntConvolve::<Modulo1000000009>::transform_ntt(monic, n * 2)
                    );
                }
                let f_double = MIntConvolve::<Modulo1000000009>::ntt_doubling(f.clone(), false);
                let mut a = a.clone();
                a.resize_with(n * 2, Zero::zero);
                assert_eq!(
                    f_double,
                    MIntConvolve::<Modulo1000000009>::transform_ntt(a, n * 2)
                );
            }

            let f = MIntConvolve::<Modulo1000000009>::transform_ntt(a.clone(), n * 2);
            let b: Vec<M> = rng.random_iter(..).take(n).collect();
            let g = MIntConvolve::<Modulo1000000009>::transform_ntt(b.clone(), n * 2);
            let mut b_neg = b.clone();
            for b in b_neg.iter_mut().skip(1).step_by(2) {
                *b = -*b;
            }

            // even_mul_normal_neg
            {
                let fg_neg = MIntConvolve::<Modulo1000000009>::even_mul_normal_neg(&f, &g);
                let ab_neg_even: Vec<_> =
                    MIntConvolve::<Modulo1000000009>::convolve(a.clone(), b_neg.clone())
                        .into_iter()
                        .step_by(2)
                        .collect();
                assert_eq!(
                    MIntConvolve::<Modulo1000000009>::inverse_transform_ntt(fg_neg, n),
                    ab_neg_even
                );
            }

            // odd_mul_normal_neg
            {
                let fg_neg = MIntConvolve::<Modulo1000000009>::odd_mul_normal_neg(&f, &g);
                let ab_neg_odd: Vec<_> =
                    MIntConvolve::<Modulo1000000009>::convolve(a.clone(), b_neg.clone())
                        .into_iter()
                        .skip(1)
                        .step_by(2)
                        .chain([M::zero()])
                        .collect();
                assert_eq!(
                    MIntConvolve::<Modulo1000000009>::inverse_transform_ntt(fg_neg, n),
                    ab_neg_odd
                );
            }
        }
    }
    #[test]
    fn test_fps_crt_product_sum_capacity() {
        use crate::{
            math::FormalPowerSeries,
            num::mint_basic::{DynMIntU32 as Mint, DynModuloU32},
        };
        enum Modulo<const P: u32> {}
        impl<const P: u32> MontgomeryReduction32 for Modulo<P> {
            const MOD: u32 = P;
        }
        impl<const P: u32> Montgomery32NttModulus for Modulo<P> {}
        type C = Convolve<(DynModuloU32, (Modulo<257>, Modulo<769>, Modulo<3329>))>;

        let mut rng = Xorshift::default();
        for modulus in [521, 2503] {
            Mint::set_mod(modulus);
            let degrees: Vec<_> = (6..=8)
                .flat_map(|k| (1 << k) - 1..=(1 << k) + 1)
                .chain((0..12).map(|_| rng.random(65..=300)))
                .collect();
            for deg in degrees {
                for random in [false, true] {
                    let mut f = vec![Mint::zero(); deg];
                    let mut power = Mint::one();
                    for (i, value) in f.iter_mut().enumerate().skip(1) {
                        power *= Mint::from(2);
                        *value = if random {
                            Mint::from(rng.random(0..modulus))
                        } else {
                            (Mint::one() - power) / Mint::from(i)
                        };
                    }
                    let mut expected = vec![Mint::zero(); deg];
                    expected[0] = Mint::one();
                    for i in 1..deg {
                        for j in 1..=i {
                            let value = f[j] * Mint::from(j) * expected[i - j];
                            expected[i] += value;
                        }
                        expected[i] /= Mint::from(i);
                    }
                    assert_eq!(
                        FormalPowerSeries::<_, C>::from_vec(f).exp(deg).data,
                        expected
                    );
                    let f = FormalPowerSeries::<_, C>::from_vec(expected);
                    let mut expected = vec![Mint::zero(); deg];
                    expected[0] = Mint::one();
                    let rhs = rng.random(5..=8);
                    for _ in 0..rhs {
                        let mut next = vec![Mint::zero(); deg];
                        for i in 0..deg {
                            for j in 0..deg - i {
                                next[i + j] += expected[i] * f[j];
                            }
                        }
                        expected = next;
                    }
                    assert_eq!(f.pow(rhs, deg).data, expected);
                }
            }
        }
        for modulus in [1031, 2503] {
            Mint::set_mod(modulus);
            for log_n in 0..=8 {
                let n = 1 << log_n;
                let f = C::transform(vec![-Mint::one(); n], n);
                let sum = C::try_dot_product([&f, &f], [&f, &f]);
                assert_eq!(sum.is_some(), C::max_product_sum_count(&f) >= 2);
                if let Some(sum) = sum {
                    assert_eq!(
                        C::inverse_transform(sum, n),
                        vec![Mint::from(2 * n as u32); n]
                    );
                }
            }
        }
        Mint::set_mod(1);
        for log_n in 0..=8 {
            let n = 1 << log_n;
            let f = C::transform_ntt(vec![Mint::zero(); n], n);
            assert_eq!(C::max_product_sum_count(&f), usize::MAX);
            assert_eq!(C::inverse_transform_ntt(f, n), vec![Mint::zero(); n]);
        }
    }

    #[test]
    fn test_crt_montgomery_coefficients() {
        let mut rng = Xorshift::default();
        let sizes: Vec<_> = (1..=8)
            .flat_map(|n| (1..=8).map(move |m| (n, m)))
            .chain((0..40).map(|_| (rng.random(280..=600), rng.random(280..=600))))
            .collect();
        for (n, m) in sizes {
            let a: Vec<MInt998244353> = rng.random_iter(..).take(n).collect();
            let b: Vec<MInt998244353> = rng.random_iter(..).take(m).collect();
            let f = MIntConvolve::<Modulo998244353>::transform(a.clone(), n);
            assert_eq!(MIntConvolve::<Modulo998244353>::inverse_transform(f, n), a);
            let f = MIntConvolve::<Modulo998244353>::transform_ntt(a.clone(), n);
            assert_eq!(
                MIntConvolve::<Modulo998244353>::inverse_transform_ntt(f, n),
                a
            );
            let mut expected = vec![0u64; n + m - 1];
            for (i, x) in a.iter().enumerate() {
                for (j, y) in b.iter().enumerate() {
                    expected[i + j] =
                        (expected[i + j] + x.inner() as u64 * y.inner() as u64) % 998244353;
                }
            }
            let actual = MIntConvolve::<Modulo998244353>::convolve(a, b);
            assert_eq!(
                actual
                    .into_iter()
                    .map(|x| x.inner() as u64)
                    .collect::<Vec<_>>(),
                expected
            );
        }
    }

    #[test]
    fn test_convolve3_periodic_coefficients() {
        use crate::num::mint_basic::{DynMIntU32 as M, DynModuloU32};
        M::set_mod(u32::MAX);
        // The signs concentrate the spectrum while both base-2^16 digits are large.
        let operand = |x: i64| -> Vec<M> {
            (0..1 << 17)
                .map(|i| M::from(if i * 121 % 251 < 126 { x } else { -x }))
                .collect()
        };
        let edge = (1i64 << 31) - (1 << 15);
        let a = operand(edge - 1);
        let b = operand(edge - (1 << 16));
        let expected = a.iter().sum::<M>() * b.iter().sum::<M>();
        let c = MIntConvolve::<DynModuloU32>::convolve(a, b);
        assert_eq!(c.into_iter().sum::<M>(), expected);
        M::set_mod(1_000_000_007);
    }

    #[test]
    fn test_scalar_ntt() {
        fn check<M, const INVERSE: bool>()
        where
            M: Montgomery32NttModulus,
        {
            let mut rng = Xorshift::default();
            scalar_ntt::<M, INVERSE>(&mut [], 1);
            for log_n in 0..=8 {
                let n = 1usize << log_n;
                let root = MInt::<M>::from(M::PRIMITIVE_ROOT).pow((M::MOD - 1) as usize / n);
                let root = if INVERSE { root.inv() } else { root };
                let scale = if INVERSE {
                    MInt::from(n).inv()
                } else {
                    MInt::one()
                };
                let rev = |i: usize| i.reverse_bits().rotate_left(log_n);
                for width in [1, 3, 8, 17] {
                    for pattern in 0..4 {
                        let input: Vec<_> = (0..n * width)
                            .map(|i| {
                                MInt::<M>::new_unchecked(match pattern {
                                    0 => 0,
                                    1 => M::MOD - 1,
                                    2 => (i / width % 2) as u32 * (M::MOD - 1),
                                    _ => rng.random(0..M::MOD),
                                })
                            })
                            .collect();
                        let mut actual = input.clone();
                        scalar_ntt::<_, INVERSE>(&mut actual, width);
                        for k in 0..n {
                            let step = root.pow(k);
                            let mut weight = scale;
                            let mut expected = vec![MInt::zero(); width];
                            for j in 0..n {
                                let start = if INVERSE { rev(j) } else { j } * width;
                                for (sum, &x) in expected.iter_mut().zip(&input[start..]) {
                                    *sum += x * weight;
                                }
                                weight *= step;
                            }
                            let start = if INVERSE { k } else { rev(k) } * width;
                            assert_eq!(actual[start..start + width], expected);
                        }
                    }
                }
            }
        }
        check::<Modulo998244353, false>();
        check::<Modulo998244353, true>();
        check::<Modulo1073479681, false>();
        check::<Modulo1073479681, true>();
        check::<Modulo2013265921, false>();
        check::<Modulo2013265921, true>();
    }

    #[test]
    fn test_mul_scalar() {
        fn check<M>()
        where
            M: Montgomery32NttModulus,
        {
            let p = M::MOD;
            let m = if p < LAZY_THRESHOLD { 2 * p } else { p };
            for x in [0, 1, p - 1, p, m - 1, 2 * m - 1] {
                for y in [0, 1, p - 1] {
                    let product = mul_scalar::<M>(x, y);
                    assert!(product < m);
                    assert_eq!(product % p, M::mod_mul(x % p, y));
                }
            }
        }
        check::<Modulo1073479681>();
        check::<Modulo2013265921>();
    }
}
