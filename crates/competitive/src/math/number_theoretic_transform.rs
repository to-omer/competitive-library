use super::{
    ConvolveSteps, MInt, MIntBase, MIntConvert, One, Zero, advise_huge_pages,
    fast_fourier_transform::ConvolveRealFft, montgomery::*,
};
#[cfg(target_arch = "x86_64")]
use super::{
    SimdBackend,
    mint_fft_convolve::{convolve_mint_avx2, convolve_u64_avx2},
    montgomery_simd, simd_backend,
};
use std::{
    cell::UnsafeCell,
    marker::PhantomData,
    num::Wrapping,
    ops::{Add, AddAssign, Mul, Neg, SubAssign},
};

#[cfg(target_arch = "x86_64")]
#[inline]
fn batch_ntt_simd_backend(len: usize, width: usize) -> SimdBackend {
    // power_projection uses power-of-two widths; SIMD scalar tails regress for some other widths.
    if width < 8 || !width.is_power_of_two() || len < width * 4 {
        SimdBackend::Scalar
    } else if width == 8 {
        if is_x86_feature_detected!("avx2") {
            SimdBackend::Avx2
        } else {
            SimdBackend::Scalar
        }
    } else {
        simd_backend()
    }
}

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
        let mut g = 3u32;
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
        while i < rank - 2 {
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
fn add_scalar<M>(x: u32, y: u32) -> u32
where
    M: Montgomery32NttModulus,
{
    let modulus = if M::MOD < LAZY_THRESHOLD {
        M::MOD * 2
    } else {
        M::MOD
    };
    let sum = x + y;
    if sum >= modulus { sum - modulus } else { sum }
}

#[inline]
fn sub_scalar<M>(x: u32, y: u32) -> u32
where
    M: Montgomery32NttModulus,
{
    let modulus = if M::MOD < LAZY_THRESHOLD {
        M::MOD * 2
    } else {
        M::MOD
    };
    if x < y { x + modulus - y } else { x - y }
}

#[inline]
fn mul_scalar<M>(x: u32, y: u32) -> u32
where
    M: Montgomery32NttModulus,
{
    if M::MOD < LAZY_THRESHOLD {
        let z = x as u64 * y as u64;
        ((z + M::R.wrapping_mul(z as u32) as u64 * M::MOD as u64) >> 32) as u32
    } else {
        M::mod_mul(x, y)
    }
}

fn ntt_scalar<M>(a: &mut [MInt<M>])
where
    M: Montgomery32NttModulus,
{
    ntt_batch_scalar(a, 1);
}

fn ntt_batch<M>(a: &mut [MInt<M>], width: usize)
where
    M: Montgomery32NttModulus,
{
    #[cfg(target_arch = "x86_64")]
    {
        match batch_ntt_simd_backend(a.len(), width) {
            SimdBackend::Avx512 => {
                // SAFETY: backend detection checked all required AVX-512 features.
                unsafe { ntt_simd::ntt_batch_avx512(a, width) };
                return;
            }
            SimdBackend::Avx2 => {
                // SAFETY: backend detection checked AVX2.
                unsafe { ntt_simd::ntt_batch_avx2::<_, false>(a, width) };
                return;
            }
            SimdBackend::Scalar => {}
        }
    }
    ntt_batch_scalar(a, width);
}

fn ntt_batch_scalar<M>(a: &mut [MInt<M>], width: usize)
where
    M: Montgomery32NttModulus,
{
    let n = a.len() / width;
    if n <= 1 {
        return;
    }
    let mut v = n / 2;
    if n.trailing_zeros() & 1 == 1 {
        let (l, r) = a.split_at_mut(v * width);
        for (x0, x1) in l.iter_mut().zip(r) {
            let a0 = *x0;
            let a1 = *x1;
            *x0 = a0 + a1;
            *x1 = a0 - a1;
        }
        v >>= 1;
    }
    let imag = MInt::<M>::new_unchecked(M::INFO.root[2]);
    while v > 1 {
        let mut w1 = MInt::<M>::one();
        let mut w2 = w1;
        let mut w3 = w1;
        for (s, a) in a.chunks_exact_mut((v << 1) * width).enumerate() {
            let (l, r) = a.split_at_mut(v * width);
            let (ll, lr) = l.split_at_mut((v >> 1) * width);
            let (rl, rr) = r.split_at_mut((v >> 1) * width);
            for (((x0, x1), x2), x3) in ll.iter_mut().zip(lr).zip(rl).zip(rr) {
                let a0 = *x0;
                let a1 = *x1 * w1;
                let a2 = *x2 * w2;
                let a3 = *x3 * w3;
                let a0pa2 = a0 + a2;
                let a0na2 = a0 - a2;
                let a1pa3 = a1 + a3;
                let a1na3imag = (a1 - a3) * imag;
                *x0 = a0pa2 + a1pa3;
                *x1 = a0pa2 - a1pa3;
                *x2 = a0na2 + a1na3imag;
                *x3 = a0na2 - a1na3imag;
            }
            let rate = &M::INFO.rate3_packed[s.trailing_ones() as usize];
            w1 *= MInt::<M>::new_unchecked(rate[1]);
            w2 *= MInt::<M>::new_unchecked(rate[3]);
            w3 *= MInt::<M>::new_unchecked(rate[5]);
        }
        v >>= 2;
    }
}

fn intt_scalar<M>(a: &mut [MInt<M>])
where
    M: Montgomery32NttModulus,
{
    intt_batch_scalar(a, 1);
}

fn intt_batch<M>(a: &mut [MInt<M>], width: usize)
where
    M: Montgomery32NttModulus,
{
    #[cfg(target_arch = "x86_64")]
    {
        match batch_ntt_simd_backend(a.len(), width) {
            SimdBackend::Avx512 => {
                // SAFETY: backend detection checked all required AVX-512 features.
                unsafe { ntt_simd::intt_batch_avx512::<_, false>(a, width) };
                return;
            }
            SimdBackend::Avx2 => {
                // SAFETY: backend detection checked AVX2.
                unsafe { ntt_simd::intt_batch_avx2::<_, false>(a, width) };
                return;
            }
            SimdBackend::Scalar => {}
        }
    }
    intt_batch_scalar(a, width);
}

fn intt_batch_scalar<M>(a: &mut [MInt<M>], width: usize)
where
    M: Montgomery32NttModulus,
{
    let n = a.len() / width;
    if n <= 1 {
        return;
    }
    // MInt is transparent over u32; lazy residues stay below 2 * MOD and are
    // normalized before the typed slice is used again.
    let a = unsafe { std::slice::from_raw_parts_mut(a.as_mut_ptr().cast::<u32>(), a.len()) };
    let mut v = 1;
    let limit = if n.trailing_zeros() & 1 == 1 {
        n / 2
    } else {
        n
    };
    let iimag = M::INFO.inv_root[2];
    while v < limit {
        let mut w1 = M::N1;
        let mut w2 = w1;
        let mut w3 = w1;
        for (s, a) in a.chunks_exact_mut((v << 2) * width).enumerate() {
            let (l, r) = a.split_at_mut((v << 1) * width);
            let (ll, lr) = l.split_at_mut(v * width);
            let (rl, rr) = r.split_at_mut(v * width);
            for (((x0, x1), x2), x3) in ll.iter_mut().zip(lr).zip(rl).zip(rr) {
                let a0 = *x0;
                let a1 = *x1;
                let a2 = *x2;
                let a3 = *x3;
                let a0pa1 = add_scalar::<M>(a0, a1);
                let a0na1 = sub_scalar::<M>(a0, a1);
                let a2pa3 = add_scalar::<M>(a2, a3);
                let a2na3iimag = mul_scalar::<M>(sub_scalar::<M>(a2, a3), iimag);
                *x0 = add_scalar::<M>(a0pa1, a2pa3);
                *x1 = mul_scalar::<M>(add_scalar::<M>(a0na1, a2na3iimag), w1);
                *x2 = mul_scalar::<M>(sub_scalar::<M>(a0pa1, a2pa3), w2);
                *x3 = mul_scalar::<M>(sub_scalar::<M>(a0na1, a2na3iimag), w3);
            }
            let rate = &M::INFO.inv_rate3_packed[s.trailing_ones() as usize];
            w1 = M::mod_mul(w1, rate[1]);
            w2 = M::mod_mul(w2, rate[3]);
            w3 = M::mod_mul(w3, rate[5]);
        }
        v <<= 2;
    }
    if n.trailing_zeros() & 1 == 1 {
        let (l, r) = a.split_at_mut(n / 2 * width);
        for (x0, x1) in l.iter_mut().zip(r) {
            let a0 = *x0;
            let a1 = *x1;
            *x0 = add_scalar::<M>(a0, a1);
            *x1 = sub_scalar::<M>(a0, a1);
        }
    }
    let inv = M::mod_inv(<M as MIntConvert<u32>>::from(n as u32));
    for a in a {
        *a = M::mod_mul(*a, inv);
    }
}

fn ntt<M>(a: &mut [MInt<M>])
where
    M: Montgomery32NttModulus,
{
    #[cfg(target_arch = "x86_64")]
    match simd_backend() {
        SimdBackend::Avx512 => unsafe { ntt_simd::ntt_batch_avx512(a, 1) },
        SimdBackend::Avx2 => unsafe { ntt_simd::ntt_batch_avx2::<_, true>(a, 1) },
        SimdBackend::Scalar => ntt_scalar(a),
    }
    #[cfg(not(target_arch = "x86_64"))]
    ntt_scalar(a);
}

fn intt<M>(a: &mut [MInt<M>])
where
    M: Montgomery32NttModulus,
{
    #[cfg(target_arch = "x86_64")]
    match simd_backend() {
        SimdBackend::Avx512 => unsafe { ntt_simd::intt_batch_avx512::<_, true>(a, 1) },
        SimdBackend::Avx2 => unsafe { ntt_simd::intt_batch_avx2::<_, true>(a, 1) },
        SimdBackend::Scalar => intt_scalar(a),
    }
    #[cfg(not(target_arch = "x86_64"))]
    intt_scalar(a);
}

fn ntt_rows<M>(a: &mut [MInt<M>], width: usize)
where
    M: Montgomery32NttModulus,
{
    for row in a.chunks_exact_mut(width) {
        ntt(row);
    }
}

fn intt_rows<M>(a: &mut [MInt<M>], width: usize)
where
    M: Montgomery32NttModulus,
{
    for row in a.chunks_exact_mut(width) {
        intt(row);
    }
}

#[cfg(target_arch = "x86_64")]
fn use_block_ntt<M>(len: usize) -> bool
where
    M: Montgomery32NttModulus,
{
    len >= 64 && M::MOD < LAZY_THRESHOLD && is_x86_feature_detected!("avx2")
}

fn pointwise_multiply<M>(f: &mut [MInt<M>], g: &[MInt<M>])
where
    M: Montgomery32NttModulus,
{
    assert!(f.len() <= g.len());
    crate::avx_helper!(
        @dispatch simd_backend, SimdBackend;
        unsafe { ntt_simd::pointwise_multiply_avx512(f, g) },
        unsafe { ntt_simd::pointwise_multiply_avx2(f, g) },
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
    crate::avx_helper!(
        @dispatch simd_backend, SimdBackend;
        unsafe { ntt_simd::pointwise_multiply_add_avx512(sum, f, g) },
        unsafe { ntt_simd::pointwise_multiply_add_avx2(sum, f, g) },
        {
            for ((sum, f), g) in sum.iter_mut().zip(f.iter()).zip(g.iter()) {
                *sum += *f * *g;
            }
        }
    )
}

#[cfg(target_arch = "x86_64")]
#[allow(unsafe_op_in_unsafe_fn)] // SIMD intrinsics and raw pointers are confined here
mod ntt_simd;

fn convolve_naive<T, const BLOCKED: bool>(a: &[T], b: &[T]) -> Vec<T>
where
    T: Copy + Zero + AddAssign<T> + Mul<Output = T>,
{
    if a.is_empty() && b.is_empty() {
        return Vec::new();
    }
    let len = a.len() + b.len() - 1;
    let mut c = vec![T::zero(); len];
    let (a, b) = if a.len() >= b.len() { (a, b) } else { (b, a) };
    if !BLOCKED {
        for (i, &b) in b.iter().enumerate() {
            for (a, c) in a.iter().zip(&mut c[i..i + a.len()]).rev() {
                *c += *a * b;
            }
        }
        return c;
    }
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

fn convolve_karatsuba<T>(a: &[T], b: &[T]) -> Vec<T>
where
    T: Copy + Zero + AddAssign<T> + SubAssign<T> + Mul<Output = T>,
{
    if a.len().min(b.len()) <= 30 {
        return convolve_naive::<_, { !cfg!(target_arch = "x86_64") }>(a, b);
    }
    let block_len = a.len().min(b.len()).next_power_of_two();
    if a.len().max(b.len()) > block_len * 4 {
        let (a, b) = if a.len() >= b.len() { (a, b) } else { (b, a) };
        let mut result = vec![T::zero(); a.len() + b.len() - 1];
        for (i, a) in a.chunks(block_len).enumerate() {
            for (value, product) in result[i * block_len..]
                .iter_mut()
                .zip(convolve_karatsuba(a, b))
            {
                *value += product;
            }
        }
        return result;
    }
    let m = a.len().max(b.len()).div_ceil(2);
    let (a0, a1) = if a.len() <= m {
        (a, &[][..])
    } else {
        a.split_at(m)
    };
    let (b0, b1) = if b.len() <= m {
        (b, &[][..])
    } else {
        b.split_at(m)
    };
    let f00 = convolve_karatsuba(a0, b0);
    let f11 = convolve_karatsuba(a1, b1);
    let mut a0a1 = a0.to_vec();
    for (a0a1, &a1) in a0a1.iter_mut().zip(a1) {
        *a0a1 += a1;
    }
    let mut b0b1 = b0.to_vec();
    for (b0b1, &b1) in b0b1.iter_mut().zip(b1) {
        *b0b1 += b1;
    }
    let mut f01 = convolve_karatsuba(&a0a1, &b0b1);
    for (f01, &f00) in f01.iter_mut().zip(&f00) {
        *f01 -= f00;
    }
    for (f01, &f11) in f01.iter_mut().zip(&f11) {
        *f01 -= f11;
    }
    let mut c = vec![T::zero(); a.len() + b.len() - 1];
    for (c, &f00) in c.iter_mut().zip(&f00) {
        *c += f00;
    }
    for (c, &f01) in c[m..].iter_mut().zip(&f01) {
        *c += f01;
    }
    for (c, &f11) in c[m << 1..].iter_mut().zip(&f11) {
        *c += f11;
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
    let same = a == b;
    let transform = |a: &[MInt<M>]| {
        let mut f = Vec::with_capacity(ntt_len);
        advise_huge_pages(&mut f);
        f.extend_from_slice(a);
        Convolve::<M>::transform_ntt(f, ntt_len)
    };
    let fa: Vec<_> = a.chunks(block_len).map(transform).collect();
    let fb: Option<Vec<_>> = if same {
        None
    } else {
        Some(b.chunks(block_len).map(transform).collect())
    };
    let b_blocks = fb.as_ref().map_or(fa.len(), Vec::len);
    let mut result = vec![MInt::<M>::zero(); len];
    for diagonal in 0..fa.len() + b_blocks - 1 {
        let mut spectrum = vec![MInt::<M>::zero(); ntt_len];
        let start = diagonal.saturating_sub(b_blocks - 1);
        for i in start..=diagonal.min(fa.len() - 1) {
            let j = diagonal - i;
            let g = if let Some(fb) = &fb { &fb[j] } else { &fa[j] };
            pointwise_multiply_add(&mut spectrum, &fa[i], g);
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

    type T = Vec<MInt<M>>;
    type F = Vec<MInt<M>>;
    fn length(t: &Self::T) -> usize {
        t.len()
    }
    fn transform(mut t: Self::T, len: usize) -> Self::F {
        #[cfg(target_arch = "x86_64")]
        let input_len = t.len();
        t.resize_with(len.max(1).next_power_of_two(), Zero::zero);
        #[cfg(target_arch = "x86_64")]
        if use_block_ntt::<M>(t.len()) {
            unsafe { ntt_simd::transform_blocks_avx2(&mut t, input_len) };
            return t;
        }
        ntt(&mut t);
        t
    }
    fn inverse_transform(mut f: Self::F, len: usize) -> Self::T {
        #[cfg(target_arch = "x86_64")]
        if use_block_ntt::<M>(f.len()) {
            unsafe { ntt_simd::inverse_transform_blocks_avx2(&mut f) };
            f.truncate(len);
            return f;
        }
        intt(&mut f);
        f.truncate(len);
        f
    }
    fn multiply(f: &mut Self::F, g: &Self::F) {
        assert_eq!(f.len(), g.len());
        #[cfg(target_arch = "x86_64")]
        if use_block_ntt::<M>(f.len()) {
            unsafe { ntt_simd::multiply_blocks_avx2(f, Some(g)) };
            return;
        }
        pointwise_multiply(f, g);
    }
    fn square(t: Self::T, len: usize) -> Self::T {
        let mut f = Self::transform(t, len);
        #[cfg(target_arch = "x86_64")]
        if use_block_ntt::<M>(f.len()) {
            unsafe { ntt_simd::multiply_blocks_avx2(&mut f, None) };
            return Self::inverse_transform(f, len);
        }
        let g = f.clone();
        Self::multiply(&mut f, &g);
        Self::inverse_transform(f, len)
    }
    fn convolve(mut a: Self::T, mut b: Self::T) -> Self::T {
        let len = (Self::length(&a) + Self::length(&b)).saturating_sub(1);
        let (threshold, naive_threshold) = (100, 60);
        #[cfg(target_arch = "x86_64")]
        let (threshold, naive_threshold) = if use_block_ntt::<M>(64) {
            (
                60,
                if M::RANK >= 13 && len <= 8192 {
                    18
                } else if M::RANK >= 19 && len <= 262144 {
                    32
                } else {
                    34
                },
            )
        } else {
            (threshold, naive_threshold)
        };
        if Self::length(&a).max(Self::length(&b)) <= threshold {
            return convolve_karatsuba(&a, &b);
        }
        if Self::length(&a).min(Self::length(&b)) <= naive_threshold {
            return convolve_naive::<_, true>(&a, &b);
        }
        let size = len.max(1).next_power_of_two();
        let max_size = 1usize << M::RANK;
        #[cfg(target_arch = "x86_64")]
        let max_size = if use_block_ntt::<M>(size) {
            max_size << 3
        } else {
            max_size
        };
        if size > max_size {
            return convolve_large_ntt(a, b);
        }
        if len <= size / 2 + 2 {
            let xa = a.pop().unwrap();
            let xb = b.pop().unwrap();
            let mut c = vec![MInt::<M>::zero(); len];
            *c.last_mut().unwrap() = xa * xb;
            for (a, c) in a.iter().zip(&mut c[b.len()..]) {
                *c += *a * xb;
            }
            for (b, c) in b.iter().zip(&mut c[a.len()..]) {
                *c += *b * xa;
            }
            let d = Self::convolve(a, b);
            for (d, c) in d.into_iter().zip(&mut c) {
                *c += d;
            }
            return c;
        }
        let same = a == b;
        #[cfg(target_arch = "x86_64")]
        if use_block_ntt::<M>(size) {
            let input_len = (a.len(), b.len());
            // The first NTT stage overwrites an all-zero upper half without reading it.
            for x in [&mut a, &mut b] {
                x.reserve(size - x.len());
                advise_huge_pages(x);
                let initialized = if x.len() <= size / 2 { size / 2 } else { size };
                x.resize_with(initialized, Zero::zero);
            }
            unsafe { ntt_simd::convolve_blocks_avx2(&mut a, &mut b, same, size, input_len) };
            a.truncate(len);
            return a;
        }
        let mut a = Self::transform(a, len);
        if same {
            for a in a.iter_mut() {
                *a *= *a;
            }
        } else {
            let b = Self::transform(b, len);
            Self::multiply(&mut a, &b);
        }
        Self::inverse_transform(a, len)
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
    for t in t {
        let t: u32 = t.into();
        f.0.push(t.into());
        f.1.push(t.into());
        f.2.push(t.into());
    }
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
            let d2 = ((c2 - MInt::<N2>::from(d1)) * t1).inner();
            let x = MInt::<N3>::new(d1) + MInt::<N3>::new(d2) * m1_3;
            let d3 = ((c3 - x) * t2).inner();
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
    fn multiply(f: &mut Self::F, g: &Self::F) {
        Convolve::<N1>::multiply(&mut f.0, &g.0);
        Convolve::<N2>::multiply(&mut f.1, &g.1);
        Convolve::<N3>::multiply(&mut f.2, &g.2);
    }
    fn convolve(a: Self::T, b: Self::T) -> Self::T {
        let max_len = Self::length(&a).max(Self::length(&b));
        let min_len = Self::length(&a).min(Self::length(&b));
        let (balanced, short) = crate::avx_helper!(@dispatch_avx2_fma (30, 10), (384, 128));
        if max_len <= balanced || min_len <= short {
            return convolve_karatsuba(&a, &b);
        }
        // Limit coefficient growth to leave headroom for FFT roundoff.
        let fft_limit = crate::avx_helper!(@dispatch_avx2_fma
            1usize << ((1u64 << 50) / <M as MIntConvert<u32>>::mod_into() as u64).ilog2().min(20), 0);
        let convolve = |a: Self::T, b: Self::T| {
            let fft_len = (a.len() + b.len() - 1).next_power_of_two();
            if fft_len <= 256 && a.len() * b.len() <= fft_len * 8 {
                return convolve_karatsuba(&a, &b);
            }
            if fft_len <= fft_limit {
                crate::avx_helper!(@dispatch_avx2_fma return unsafe {
                    convolve_mint_avx2(a, b)
                }, ());
            }
            convolve_mint_crt::<M, N1, N2, N3>(a, b)
        };
        let block_len = min_len.next_power_of_two() * 8 - min_len + 1;
        let block_len = if min_len <= fft_limit / 2 {
            block_len.min(fft_limit - min_len + 1)
        } else {
            block_len
        };
        if max_len <= block_len {
            return convolve(a, b);
        }
        let (a, b) = if a.len() >= b.len() { (a, b) } else { (b, a) };
        let mut result = vec![MInt::<M>::zero(); a.len() + b.len() - 1];
        for (i, a) in a.chunks(block_len).enumerate() {
            let product = convolve(a.to_vec(), b.clone());
            for (value, product) in result[i * block_len..].iter_mut().zip(product) {
                *value += product;
            }
        }
        result
    }
}

fn convolve_mint_crt<M, N1, N2, N3>(a: MVec<M>, b: MVec<M>) -> MVec<M>
where
    M: MIntConvert + MIntConvert<u32>,
    N1: Montgomery32NttModulus,
    N2: Montgomery32NttModulus,
    N3: Montgomery32NttModulus,
{
    let convolve = |a: MVec<M>, b: MVec<M>| {
        let a_len = a.len();
        let b_len = b.len();
        let a = convert_crt_input(a, a_len);
        let b = convert_crt_input(b, b_len);
        reconstruct_mint_crt((
            Convolve::<N1>::convolve(a.0, b.0),
            Convolve::<N2>::convolve(a.1, b.1),
            Convolve::<N3>::convolve(a.2, b.2),
        ))
    };
    let modulus = <M as MIntConvert<u32>>::mod_into() as u128;
    let capacity = N1::MOD as u128 * N2::MOD as u128 * N3::MOD as u128;
    if a.len().min(b.len()) as u128 * (modulus - 1).pow(2) < capacity {
        return convolve(a, b);
    }
    let block_len = ((capacity - 1) / (modulus - 1).pow(2)) as usize;
    if block_len == 0 {
        return convolve_naive::<_, true>(&a, &b);
    }
    let mut result = vec![MInt::<M>::zero(); a.len() + b.len() - 1];
    for (i, a) in a.chunks(block_len).enumerate() {
        for (j, b) in b.chunks(block_len).enumerate() {
            let product = convolve(a.to_vec(), b.to_vec());
            for (value, product) in result[(i + j) * block_len..].iter_mut().zip(product) {
                *value += product;
            }
        }
    }
    result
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
        let max_len = Self::length(&a).max(Self::length(&b));
        let min_len = Self::length(&a).min(Self::length(&b));
        let (balanced, short) = crate::avx_helper!(@dispatch_avx2_fma (300, 64), (1536, 512));
        if max_len <= balanced || min_len <= short {
            let a_wrapping: &[Wrapping<u64>] =
                unsafe { std::slice::from_raw_parts(a.as_ptr().cast(), a.len()) };
            let b_wrapping: &[Wrapping<u64>] =
                unsafe { std::slice::from_raw_parts(b.as_ptr().cast(), b.len()) };
            let mut c = std::mem::ManuallyDrop::new(if max_len <= 300 || min_len > 60 {
                convolve_karatsuba(a_wrapping, b_wrapping)
            } else {
                convolve_naive::<_, true>(a_wrapping, b_wrapping)
            });
            return unsafe { Vec::from_raw_parts(c.as_mut_ptr().cast(), c.len(), c.capacity()) };
        }
        let len = (Self::length(&a) + Self::length(&b)).saturating_sub(1);
        let block_len = if min_len >= 1 << 20 {
            1 << 20
        } else {
            (min_len.next_power_of_two() * 8).min(1 << 21) - min_len + 1
        };
        if max_len <= block_len {
            return convolve_u64_fft(a, b);
        }
        let mut result = vec![0u64; len];
        for (i, a) in a.chunks(block_len).enumerate() {
            for (j, b) in b.chunks(block_len).enumerate() {
                if a.len().min(b.len()) <= 60 {
                    for (x, &a) in a.iter().enumerate() {
                        for (y, &b) in b.iter().enumerate() {
                            let value = &mut result[(i + j) * block_len + x + y];
                            *value = value.wrapping_add(a.wrapping_mul(b));
                        }
                    }
                    continue;
                }
                let product = convolve_u64_fft(a.to_vec(), b.to_vec());
                for (value, product) in result[(i + j) * block_len..].iter_mut().zip(product) {
                    *value = value.wrapping_add(product);
                }
            }
        }
        result
    }
}

fn convolve_u64_fft(a: Vec<u64>, b: Vec<u64>) -> Vec<u64> {
    // Keep limb convolutions below 2^47 at the 2^21 FFT limit.
    crate::avx_helper!(@dispatch_avx2_fma return unsafe {
        convolve_u64_avx2(a, b)
    }, ());
    convolve_u64_fft_scalar(a, b)
}

fn convolve_u64_fft_scalar(a: Vec<u64>, b: Vec<u64>) -> Vec<u64> {
    fn split(values: &[u64]) -> [Vec<i64>; 5] {
        let mut result = std::array::from_fn(|_| Vec::with_capacity(values.len()));
        for mut value in values.iter().copied() {
            for part in &mut result {
                let digit = ((value << 51) as i64) >> 51;
                part.push(digit);
                value = (value >> 13).wrapping_add(u64::from(digit < 0));
            }
        }
        result
    }

    let len = a.len() + b.len() - 1;
    let transform = |values: &[u64]| {
        if values.iter().any(|&value| value > u32::MAX as u64) {
            return split(values).map(|part| ConvolveRealFft::transform(part, len));
        }
        let [a, b, c, _, _] = split(values);
        let a = ConvolveRealFft::transform(a, len);
        let size = a.len();
        [
            a,
            ConvolveRealFft::transform(b, len),
            ConvolveRealFft::transform(c, len),
            vec![Zero::zero(); size],
            vec![Zero::zero(); size],
        ]
    };
    let fa = transform(&a);
    drop(a);
    let fb = transform(&b);
    drop(b);
    let values: [Vec<i64>; 5] = std::array::from_fn(|part| {
        let mut sum = fa[0].clone();
        ConvolveRealFft::multiply(&mut sum, &fb[part]);
        for left in 1..=part {
            let mut product = fa[left].clone();
            ConvolveRealFft::multiply(&mut product, &fb[part - left]);
            for (sum, product) in sum.iter_mut().zip(product) {
                *sum += product;
            }
        }
        ConvolveRealFft::inverse_transform(sum, len)
    });
    (0..len)
        .map(|i| {
            (values[0][i] as u64)
                .wrapping_add((values[1][i] as u64) << 13)
                .wrapping_add((values[2][i] as u64) << 26)
                .wrapping_add((values[3][i] as u64) << 39)
                .wrapping_add((values[4][i] as u64) << 52)
        })
        .collect()
}

pub trait NttReuse: ConvolveSteps {
    const MULTIPLE: bool = true;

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

    fn power_projection_step(
        p_flat: Self::T,
        q_flat: Self::T,
        n: usize,
        py: usize,
        qy: usize,
    ) -> (Self::T, Self::T) {
        let base = n * 2;
        let len_p = base * py;
        let len_q = base * qy;
        let len = (len_p + len_q - 1).max(len_q + len_q - 1);
        let half = len.max(1).next_power_of_two() / 2;

        let p_fft = Self::transform_ntt(p_flat, len);
        let q_fft = Self::transform_ntt(q_flat, len);
        let pr_fft = Self::odd_mul_normal_neg(&p_fft, &q_fft);
        let qr_fft = Self::even_mul_normal_neg(&q_fft, &q_fft);
        (
            Self::inverse_transform_ntt(pr_fft, half),
            Self::inverse_transform_ntt(qr_fft, half),
        )
    }

    /// Starting with `p = 1 - f(y)/y`, eliminates the signs of the input variable
    /// until `1 - p = (y / f_inv(y))^r` modulo `y^precision`, where `r` is the
    /// next power of two. The input has between one and `precision` coefficients.
    fn reversion_norms(p: Self::T, precision: usize) -> Self::T;
}

fn reversion_norms<C, A>(mut p: Vec<A>, precision: usize) -> Vec<A>
where
    C: ConvolveSteps<T = Vec<A>>,
    A: Clone + Zero + One + Add<Output = A> + Neg<Output = A> + AddAssign + SubAssign,
{
    let mut width = 1;
    while width < precision.div_ceil(2) {
        p = reversion_product::<C, A>(p, width, precision);
        width *= 2;
    }
    if width < precision {
        let low = p[..width.min(p.len())].to_vec();
        let square = C::convolve(low.clone(), low);
        p.resize_with(precision, A::zero);
        for x in &mut p {
            *x += x.clone();
        }
        for (x, y) in p.iter_mut().zip(square) {
            *x -= y;
        }
    }
    p
}

fn reversion_product<C, A>(p: Vec<A>, width: usize, precision: usize) -> Vec<A>
where
    C: ConvolveSteps<T = Vec<A>>,
    A: Clone + One + Add<Output = A> + Neg<Output = A> + AddAssign,
{
    // For Q(x,y) = y^width + x A(x,y), deg_y A < width, the blocks of
    // Q(±y^width,y)/y^width differ by alternating signs in A.
    let mut reflected = p.clone();
    for block in reflected.chunks_mut(width).step_by(2) {
        for x in block {
            *x = -x.clone();
        }
    }
    reflected[0] += A::one() + A::one();
    // Odd powers of x cancel. Each remaining block now has width 2*width.
    let mut product = C::convolve(p, reflected);
    product.truncate(precision);
    product
}

thread_local!(
    static BIT_REVERSE: UnsafeCell<Vec<Vec<usize>>> = const { UnsafeCell::new(vec![]) };
);

impl<M> NttReuse for Convolve<M>
where
    M: Montgomery32NttModulus,
{
    const MULTIPLE: bool = false;

    fn transform_ntt(mut t: Self::T, len: usize) -> Self::F {
        t.resize_with(len.max(1).next_power_of_two(), Zero::zero);
        ntt(&mut t);
        t
    }

    fn inverse_transform_ntt(mut f: Self::F, len: usize) -> Self::T {
        intt(&mut f);
        f.truncate(len);
        f
    }

    fn ntt_doubling(mut f: Self::F, monic: bool) -> Self::F {
        let n = f.len();
        let k = n.trailing_zeros() as usize;
        let mut a = Self::inverse_transform_ntt(f.clone(), n);
        if monic {
            a[0] -= MInt::<M>::from(2);
        }
        let zeta = MInt::<M>::new_unchecked(M::INFO.root[k + 1]);
        let zeta2 = zeta * zeta;
        let mut rot = [MInt::one(), zeta, zeta2, zeta2 * zeta];
        let step = zeta2 * zeta2;
        for a in a.chunks_mut(4) {
            for (a, rot) in a.iter_mut().zip(&mut rot) {
                *a *= *rot;
                *rot *= step;
            }
        }
        f.extend(Self::transform_ntt(a, n));
        f
    }

    fn even_mul_normal_neg(f: &Self::F, g: &Self::F) -> Self::F {
        assert_eq!(f.len(), g.len());
        assert!(f.len().is_power_of_two());
        assert!(f.len() >= 2);
        if std::ptr::eq(f, g) {
            return f.as_chunks::<2>().0.iter().map(|a| a[0] * a[1]).collect();
        }
        let inv2 = MInt::<M>::from(2).inv();
        let n = f.len() / 2;
        (0..n)
            .map(|i| (f[i << 1] * g[i << 1 | 1] + f[i << 1 | 1] * g[i << 1]) * inv2)
            .collect()
    }

    fn odd_mul_normal_neg(f: &Self::F, g: &Self::F) -> Self::F {
        assert_eq!(f.len(), g.len());
        assert!(f.len().is_power_of_two());
        assert!(f.len() >= 2);
        let mut inv2 = MInt::<M>::from(2).inv();
        let n = f.len() / 2;
        let k = f.len().trailing_zeros() as usize;
        let mut h = vec![MInt::<M>::zero(); n];
        let w = MInt::<M>::new_unchecked(M::INFO.inv_root[k]);
        BIT_REVERSE.with(|br| {
            let br = unsafe { &mut *br.get() };
            if br.len() < k {
                br.resize_with(k, Default::default);
            }
            let k = k - 1;
            if br[k].is_empty() {
                let mut v = vec![0; 1 << k];
                for i in 0..1 << k {
                    v[i] = (v[i >> 1] >> 1) | ((i & 1) << k.saturating_sub(1));
                }
                br[k] = v;
            }
            for &i in &br[k] {
                h[i] = (f[i << 1] * g[i << 1 | 1] - f[i << 1 | 1] * g[i << 1]) * inv2;
                inv2 *= w;
            }
        });
        h
    }

    fn multiply_prefix(f: &mut Self::F, g: &Self::F) {
        pointwise_multiply(f, g);
    }

    fn multiply_add(sum: &mut Self::F, f: &Self::F, g: &Self::F) {
        assert!(sum.len() == f.len() && sum.len() == g.len());
        pointwise_multiply_add(sum, f, g);
    }

    fn power_projection_step(
        p_flat: Vec<MInt<M>>,
        q_flat: Vec<MInt<M>>,
        n: usize,
        py: usize,
        qy: usize,
    ) -> (Vec<MInt<M>>, Vec<MInt<M>>) {
        let high_degree = (qy - 1) * 2;
        let rows = (py + qy - 1).max(high_degree).next_power_of_two();
        let cols = n * 2;
        let size = rows * cols;
        let mut p = p_flat;
        p.resize_with(size, MInt::<M>::zero);
        ntt_rows(&mut p, cols);
        ntt_batch(&mut p, cols);

        let mut q = q_flat;
        q.resize_with(size, MInt::<M>::zero);
        ntt_rows(&mut q, cols);
        let q_high = (rows == high_degree).then(|| q[(qy - 1) * cols..qy * cols].to_vec());
        ntt_batch(&mut q, cols);

        let half = cols / 2;
        let mut odd_factor = vec![MInt::<M>::zero(); half];
        let mut factor = MInt::<M>::from(2).inv();
        let k = cols.trailing_zeros() as usize;
        let w = MInt::<M>::new_unchecked(M::INFO.inv_root[k]);
        BIT_REVERSE.with(|br| {
            let br = unsafe { &mut *br.get() };
            if br.len() < k {
                br.resize_with(k, Default::default);
            }
            let k = k - 1;
            if br[k].is_empty() {
                let mut v = vec![0; 1 << k];
                for i in 0..1 << k {
                    v[i] = (v[i >> 1] >> 1) | ((i & 1) << k.saturating_sub(1));
                }
                br[k] = v;
            }
            for &i in &br[k] {
                odd_factor[i] = factor;
                factor *= w;
            }
        });

        let mut pr = vec![MInt::<M>::zero(); rows * half];
        let mut qr = vec![MInt::<M>::zero(); rows * half];
        for i in 0..pr.len() {
            pr[i] = (p[i << 1] * q[i << 1 | 1] - p[i << 1 | 1] * q[i << 1])
                * odd_factor[i & (half - 1)];
            qr[i] = q[i << 1] * q[i << 1 | 1];
        }
        intt_batch(&mut pr, half);
        intt_rows(&mut pr, half);
        intt_batch(&mut qr, half);
        intt_rows(&mut qr, half);

        if let Some(q_high) = q_high {
            let mut q_high_even = vec![MInt::<M>::zero(); half];
            for i in 0..half {
                q_high_even[i] = q_high[i << 1] * q_high[i << 1 | 1];
            }
            intt(&mut q_high_even);
            for (value, high) in qr.iter_mut().zip(&q_high_even) {
                *value -= *high;
            }
            qr.extend_from_slice(&q_high_even);
        }
        (pr, qr)
    }

    fn reversion_norms(mut p: Self::T, precision: usize) -> Self::T {
        if precision.next_power_of_two() > 1usize << M::RANK {
            return reversion_norms::<Self, _>(p, precision);
        }
        let mut width = 1;
        let direct = precision.div_ceil(16);
        while width < direct {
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
                    unsafe { ntt_simd::reversion_product_avx2(&mut p, &mut q, used, width) };
                    if precision > half {
                        p[half] += extra;
                    }
                    width *= 2;
                }
                p.truncate(precision);
                break;
            }
            p = reversion_product::<Self, _>(p, width, precision);
            width *= 2;
        }
        p.resize(precision, MInt::zero());
        while width < precision {
            let blocks = (precision - 1) / (2 * width) * 2 + 1;
            let spectra: Vec<_> = p
                .chunks(width)
                .take(blocks)
                .map(|v| Self::transform(v.to_vec(), 2 * width))
                .collect();
            for v in &mut p {
                *v += *v;
            }
            for (j, out) in p.chunks_mut(2 * width).enumerate() {
                let mut sum = spectra[j].clone();
                Self::multiply(&mut sum, &spectra[j]);
                // Only pairs of block indices adding to 2*j survive reflection.
                for i in 0..j {
                    let mut product = spectra[i].clone();
                    Self::multiply(&mut product, &spectra[2 * j - i]);
                    for (v, t) in sum.iter_mut().zip(product) {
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
            width *= 2;
        }
        p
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
            assert_eq!(f.len(), g.len());
            assert!(f.len().is_power_of_two());
            assert!(f.len() >= 2);
            let mut inv2 = MInt::<M>::from(2).inv();
            let u = MInt::<M>::new(m) * MInt::<M>::from(f.len() as u32);
            let n = f.len() / 2;
            let k = f.len().trailing_zeros() as usize;
            let mut h = vec![MInt::<M>::zero(); n];
            let w = MInt::<M>::new_unchecked(M::INFO.inv_root[k]);
            BIT_REVERSE.with(|br| {
                let br = unsafe { &mut *br.get() };
                if br.len() < k {
                    br.resize_with(k, Default::default);
                }
                let k = k - 1;
                if br[k].is_empty() {
                    let mut v = vec![0; 1 << k];
                    for i in 0..1 << k {
                        v[i] = (v[i >> 1] >> 1) | ((i & 1) << k.saturating_sub(1));
                    }
                    br[k] = v;
                }
                for &i in &br[k] {
                    h[i] = (f[i << 1]
                        * if i == 0 {
                            g[i << 1 | 1] + u
                        } else {
                            g[i << 1 | 1]
                        }
                        - f[i << 1 | 1] * g[i << 1])
                        * inv2;
                    inv2 *= w;
                }
            });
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

    fn reversion_norms(p: Self::T, precision: usize) -> Self::T {
        reversion_norms::<Self, _>(p, precision)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::num::{mint_basic::Modulo1000000009, montgomery::MInt998244353};
    #[cfg(target_arch = "x86_64")]
    use crate::tools::avx512_supported;
    use crate::tools::{
        Xorshift,
        testutil::{exhaustive_sequences, sample_usize},
    };

    #[cfg(target_arch = "x86_64")]
    enum Modulo1073479681 {}
    #[cfg(target_arch = "x86_64")]
    impl MontgomeryReduction32 for Modulo1073479681 {
        const MOD: u32 = 1073479681;
    }
    #[cfg(target_arch = "x86_64")]
    impl Montgomery32NttModulus for Modulo1073479681 {}

    #[test]
    fn test_ntt_batch() {
        fn check<M: Montgomery32NttModulus>() {
            let mut rng = Xorshift::default();
            for log_n in 0..=8 {
                let n = 1 << log_n;
                for width in 1..=64 {
                    let input: Vec<MInt<M>> = rng.random_iter(..).take(n * width).collect();
                    let mut expected = input.clone();
                    ntt_batch_scalar(&mut expected, width);

                    let mut actual = input.clone();
                    ntt_batch(&mut actual, width);
                    assert_eq!(actual, expected);
                    intt_batch(&mut actual, width);
                    assert_eq!(actual, input);

                    #[cfg(target_arch = "x86_64")]
                    if is_x86_feature_detected!("avx2") {
                        let mut actual = input.clone();
                        unsafe { ntt_simd::ntt_batch_avx2::<_, true>(&mut actual, width) };
                        assert_eq!(actual, expected);
                        unsafe { ntt_simd::intt_batch_avx2::<_, true>(&mut actual, width) };
                        assert_eq!(actual, input);
                    }

                    #[cfg(target_arch = "x86_64")]
                    if avx512_supported() {
                        let mut actual = input.clone();
                        unsafe { ntt_simd::ntt_batch_avx512(&mut actual, width) };
                        assert_eq!(actual, expected);
                        unsafe { ntt_simd::intt_batch_avx512::<_, false>(&mut actual, width) };
                        assert_eq!(actual, input);
                    }
                }
            }
        }

        enum Modulo2013265921 {}
        impl MontgomeryReduction32 for Modulo2013265921 {
            const MOD: u32 = 2013265921;
        }
        impl Montgomery32NttModulus for Modulo2013265921 {
            const PRIMITIVE_ROOT: u32 = 31;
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
            assert_eq!(c, convolve_naive::<_, true>(&a, &b));
            assert_eq!(c, convolve_naive::<_, true>(&b, &a));
        }
    }

    #[test]
    fn test_convolve_karatsuba() {
        let mut rng = Xorshift::default();
        for _ in 0..1000 {
            let n = if rng.gen_bool(0.1) {
                rng.random(201..=4096)
            } else {
                rng.random(0..=200)
            };
            let m = rng.random(0..=200);
            let a: Vec<u32> = rng.random_iter(0u32..1000).take(n).collect();
            let b: Vec<u32> = rng.random_iter(0u32..1000).take(m).collect();
            let mut c = vec![0u32; (n + m).saturating_sub(1)];
            for i in 0..n {
                for j in 0..m {
                    c[i + j] += a[i] * b[j];
                }
            }
            let d = convolve_karatsuba(&a, &b);
            assert_eq!(c, d);
            assert_eq!(c, convolve_karatsuba(&b, &a));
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
                    assert_eq!(
                        convolve_naive::<_, true>(&a, &b),
                        Convolve::<M>::convolve(a, b)
                    );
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
            if let (Some(&x), Some(&y)) = (a.first(), b.first())
                && a.iter().all(|&v| v == x)
                && b.iter().all(|&v| v == y)
            {
                for (i, value) in c.iter_mut().enumerate() {
                    let count = (i + 1).min(n).min(m).min(n + m - 1 - i) as u64;
                    *value = count.wrapping_mul(x).wrapping_mul(y);
                }
            } else {
                for (i, &x) in a.iter().enumerate() {
                    for (j, &y) in b.iter().enumerate() {
                        c[i + j] = c[i + j].wrapping_add(x.wrapping_mul(y));
                    }
                }
            }
            c
        };
        let mut rng = Xorshift::default();
        let inputs: Vec<_> = exhaustive_sequences([0u64, 1, u64::MAX], 0..=3).collect();
        let exhaustive = inputs
            .iter()
            .flat_map(|a| inputs.iter().map(move |b| (a.clone(), b.clone())));
        let mut cases = Vec::new();
        let lengths: Vec<_> = (0..=5)
            .flat_map(|n| (0..=5).map(move |m| (n, m)))
            .chain((0..1000).map(|_| {
                if rng.gen_bool(0.01) {
                    (rng.random(1537..=2000), rng.random(513..=800))
                } else {
                    (rng.random(0..=400), rng.random(0..=400))
                }
            }))
            .collect();
        for (n, m) in lengths {
            let a: Vec<u64> = if rng.gen_bool(0.5) {
                rng.random_iter(0..=u32::MAX as u64).take(n).collect()
            } else {
                rng.random_iter(..).take(n).collect()
            };
            let b: Vec<u64> = if rng.gen_bool(0.5) {
                rng.random_iter(0..=u32::MAX as u64).take(m).collect()
            } else {
                rng.random_iter(..).take(m).collect()
            };
            cases.push((a, b));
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
        limits.sort_unstable();
        limits.dedup();
        for &a in &limits {
            for &b in &limits {
                let n = rng.random(1537..=2000);
                let m = rng.random(513..=800);
                cases.push((vec![a; n], vec![b; m]));
            }
        }
        for (a, b) in exhaustive.chain(cases) {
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
        }

        for shift in [12, 15] {
            let n = (1 << 19) + rng.random(1usize..1024);
            let m = (1 << 19) + rng.random(1usize..1024);
            let x = (rng.rand64() | 1) << shift;
            let y = (rng.rand64() | 1) << shift;
            let alternating = rng.gen_bool(0.5);
            let a = (0..n)
                .map(|i| {
                    if alternating && i & 1 == 1 {
                        x.wrapping_neg()
                    } else {
                        x
                    }
                })
                .collect();
            let b = (0..m)
                .map(|i| {
                    if alternating && i & 1 == 1 {
                        y.wrapping_neg()
                    } else {
                        y
                    }
                })
                .collect();
            let actual = U64Convolve::convolve(a, b);
            assert_eq!(actual.len(), n + m - 1);
            for (i, actual) in actual.into_iter().enumerate() {
                let count = (i + 1).min(n).min(m).min(n + m - 1 - i) as u64;
                let expected = count.wrapping_mul(x).wrapping_mul(y);
                let expected = if alternating && i & 1 == 1 {
                    expected.wrapping_neg()
                } else {
                    expected
                };
                assert_eq!(actual, expected, "{n}x{m}/{shift}/{i}");
            }
        }
        let n = (1 << 21) + rng.random(1usize..1024);
        let m = rng.random(1537usize..4096);
        let x = rng.rand64();
        let y = rng.rand64();
        let actual = U64Convolve::convolve(vec![x; n], vec![y; m]);
        assert_eq!(actual.len(), n + m - 1);
        for (i, actual) in actual.into_iter().enumerate() {
            let count = (i + 1).min(n).min(m).min(n + m - 1 - i) as u64;
            assert_eq!(actual, count.wrapping_mul(x).wrapping_mul(y));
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
}
