use super::{
    MInt, MIntConvert, advise_huge_pages,
    partial_fft::{
        avx512::{
            Complex8, add, complex_mul, fft_soa, ifft_soa, load, mul, multiply_accumulate, splat,
            store,
        },
        eval_twiddle, with_roots,
    },
};
use std::arch::x86_64::*;

#[target_feature(enable = "avx2,fma,avx512f")]
pub fn convolve_mint_fft<M>(a: Vec<MInt<M>>, b: Vec<MInt<M>>) -> Vec<MInt<M>>
where
    M: MIntConvert + MIntConvert<u32>,
{
    let len = a.len() + b.len() - 1;
    let n = len.max(16).next_power_of_two() / 2;
    let modulus = <M as MIntConvert<u32>>::mod_into() as i64;
    let split = (modulus as f64).sqrt() as i64 + 1;
    let (mut a0, mut a1) = split_coefficients(a, n, modulus, split);
    let (mut b0, mut b1) = split_coefficients(b, n, modulus, split);
    fft_soa(&mut a0);
    fft_soa(&mut a1);
    fft_soa(&mut b0);
    fft_soa(&mut b1);
    dot_soa(&mut a0, &mut a1, &mut b0, &mut b1);
    ifft_soa(&mut a0);
    ifft_soa(&mut a1);
    ifft_soa(&mut b0);
    ifft_soa(&mut b1);
    let split2 = (split * split % modulus) as f64;
    let split = splat(split as f64);
    let split2 = splat(split2);
    let inverse = splat(1.0 / modulus as f64);
    let modulus = splat(modulus as f64);
    let mut result = vec![MInt::<M>::from(0u32); len];
    for (block, ((a0, a1), b0)) in a0.iter().zip(&a1).zip(&b0).enumerate() {
        let (lo, ab, hi, ba) = (load(a0), load(a1), load(b0), load(&b1[block]));
        for (part, values) in [[lo.0, ab.0, hi.0, ba.0], [lo.1, ab.1, hi.1, ba.1]]
            .into_iter()
            .enumerate()
        {
            // Adding the cross terms before rounding doubles their maximum magnitude.
            let [lo, ab, hi, ba] = values.map(|value| {
                _mm512_roundscale_pd::<{ _MM_FROUND_TO_NEAREST_INT | _MM_FROUND_NO_EXC }>(value)
            });
            let lo = reduce_mod(lo, modulus, inverse);
            let cross = reduce_mod(add(ab, ba), modulus, inverse);
            let hi = reduce_mod(hi, modulus, inverse);
            let value = _mm512_fmadd_pd(hi, split2, _mm512_fmadd_pd(cross, split, lo));
            let value = reduce_mod(value, modulus, inverse);
            let negative = _mm512_cmp_pd_mask::<_CMP_LT_OQ>(value, splat(0.));
            let value = _mm512_mask_add_pd(value, negative, value, modulus);
            // SAFETY: the register contains eight initialized u32 residues.
            let residues: [u32; 8] = unsafe { std::mem::transmute(_mm512_cvtpd_epu32(value)) };
            for (lane, value) in residues.into_iter().enumerate() {
                let i = block * 8 + lane + part * n;
                if i < len {
                    let modulus = <M as MIntConvert<u32>>::mod_into();
                    // Expose the reduced range to the conversion's remainder operation.
                    result[i] = MInt::<M>::from(if value < modulus {
                        value
                    } else {
                        value % modulus
                    });
                }
            }
        }
    }
    result
}

#[target_feature(enable = "avx2,fma,avx512f")]
#[inline]
fn reduce_mod(value: __m512d, modulus: __m512d, inverse: __m512d) -> __m512d {
    let quotient = _mm512_roundscale_pd::<{ _MM_FROUND_TO_NEAREST_INT | _MM_FROUND_NO_EXC }>(mul(
        value, inverse,
    ));
    _mm512_fnmadd_pd(quotient, modulus, value)
}

#[target_feature(enable = "avx2,fma,avx512f")]
fn split_coefficients<M>(
    values: Vec<MInt<M>>,
    n: usize,
    modulus: i64,
    split: i64,
) -> (Vec<Complex8>, Vec<Complex8>)
where
    M: MIntConvert + MIntConvert<u32>,
{
    let mut low = Vec::<Complex8>::with_capacity(n / 8);
    let mut high = Vec::<Complex8>::with_capacity(n / 8);
    advise_huge_pages(&mut low);
    advise_huge_pages(&mut high);
    let split = splat(split as f64);
    for i in (0..values.len()).step_by(8) {
        let mut centered = [0i32; 8];
        for lane in 0..8.min(values.len() - i) {
            let mut value = u32::from(values[i + lane]) as i64;
            if value * 2 > modulus {
                value -= modulus;
            }
            centered[lane] = value as i32;
        }
        // SAFETY: the input register contains exactly one i32 per result lane.
        let value =
            _mm512_cvtepi32_pd(unsafe { std::mem::transmute::<[i32; 8], __m256i>(centered) });
        let upper = _mm512_roundscale_pd::<{ _MM_FROUND_TO_NEAREST_INT | _MM_FROUND_NO_EXC }>(
            _mm512_div_pd(value, split),
        );
        let lower = _mm512_fnmadd_pd(upper, split, value);
        for (blocks, value) in [(&mut low, lower), (&mut high, upper)] {
            // SAFETY: SIMD and array layouts have the same initialized f64 lanes.
            let re = unsafe { std::mem::transmute::<__m512d, [f64; 8]>(value) };
            if i < n {
                blocks.push(Complex8 { re, im: [0.; 8] });
            } else {
                blocks[(i - n) / 8].im = re;
            }
        }
    }
    low.resize(n / 8, Complex8::default());
    high.resize(n / 8, Complex8::default());
    (low, high)
}

#[target_feature(enable = "avx2,fma,avx512f")]
fn dot_soa(a0: &mut [Complex8], a1: &mut [Complex8], b0: &mut [Complex8], b1: &mut [Complex8]) {
    let blocks = a0.len();
    with_roots(2 * blocks, |cache| {
        for i in 0..blocks {
            let (cr, ci) = load(&b0[i]);
            let (dr, di) = load(&b1[i]);
            let mut c0r = splat(0.);
            let mut c0i = splat(0.);
            let mut cross_ab = (splat(0.), splat(0.));
            let mut cross_ba = (splat(0.), splat(0.));
            let mut c2r = splat(0.);
            let mut c2i = splat(0.);
            let w = eval_twiddle(cache, 1, blocks, i);
            let wr = splat(w.re);
            let wi = splat(w.im);
            let cw = complex_mul(cr, ci, wr, wi);
            let dw = complex_mul(dr, di, wr, wi);
            for lane in 0..8 {
                let (cr, ci) = (shift(cr, cw.0, lane), shift(ci, cw.1, lane));
                let (dr, di) = (shift(dr, dw.0, lane), shift(di, dw.1, lane));
                let ar = splat(a0[i].re[lane]);
                let ai = splat(a0[i].im[lane]);
                let br = splat(a1[i].re[lane]);
                let bi = splat(a1[i].im[lane]);
                multiply_accumulate(&mut c0r, &mut c0i, ar, ai, cr, ci);
                multiply_accumulate(&mut cross_ab.0, &mut cross_ab.1, ar, ai, dr, di);
                multiply_accumulate(&mut cross_ba.0, &mut cross_ba.1, br, bi, cr, ci);
                multiply_accumulate(&mut c2r, &mut c2i, br, bi, dr, di);
            }
            store(&mut a0[i], c0r, c0i);
            store(&mut a1[i], cross_ab.0, cross_ab.1);
            store(&mut b0[i], c2r, c2i);
            store(&mut b1[i], cross_ba.0, cross_ba.1);
        }
    });
}

#[inline]
#[target_feature(enable = "avx2,fma,avx512f")]
fn shift(v: __m512d, wrapped: __m512d, lane: usize) -> __m512d {
    let offsets = _mm512_setr_epi64(0, 1, 2, 3, 4, 5, 6, 7);
    let indices = _mm512_sub_epi64(offsets, _mm512_set1_epi64(lane as i64));
    _mm512_permutex2var_pd(v, indices, wrapped)
}
