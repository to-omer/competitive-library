use super::{MInt, MIntConvert, advise_huge_pages, partial_fft};

#[target_feature(enable = "avx2,fma")]
pub fn convolve_mint_fft<M>(a: Vec<MInt<M>>, b: Vec<MInt<M>>) -> Vec<MInt<M>>
where
    M: MIntConvert + MIntConvert<u32>,
{
    if is_x86_feature_detected!("avx512f") {
        return unsafe { avx512::convolve_mint(a, b) };
    }
    avx2::convolve_mint(a, b)
}

macro_rules! fft_products {
    ($feature:literal, $lanes:literal) => {
        #[target_feature(enable = $feature)]
        #[inline]
        fn round_i64(value: Vector) -> [i64; $lanes] {
            let magic = splat((3i64 << 51) as f64);
            let rounded = sub_i64(as_integer(add(value, magic)), as_integer(magic));
            // SAFETY: SIMD and array layouts have the same initialized i64 lanes.
            unsafe { std::mem::transmute(rounded) }
        }

        #[target_feature(enable = $feature)]
        #[inline]
        fn reduce_mod(value: Vector, modulus: Vector, inverse: Vector) -> Vector {
            let quotient =
                round_pd::<{ _MM_FROUND_TO_NEAREST_INT | _MM_FROUND_NO_EXC }>(mul(value, inverse));
            fnmadd(quotient, modulus, value)
        }

        #[target_feature(enable = $feature)]
        fn split_coefficients<M>(
            values: Vec<MInt<M>>,
            n: usize,
            modulus: i64,
            split: i64,
        ) -> (Vec<Block>, Vec<Block>)
        where
            M: MIntConvert + MIntConvert<u32>,
        {
            let mut low = Vec::<Block>::with_capacity(n / $lanes);
            let mut high = Vec::<Block>::with_capacity(n / $lanes);
            advise_huge_pages(&mut low);
            advise_huge_pages(&mut high);
            let split = splat(split as f64);
            for i in (0..values.len()).step_by($lanes) {
                let mut centered = [0i32; $lanes];
                for lane in 0..$lanes.min(values.len() - i) {
                    let mut value = u32::from(values[i + lane]) as i64;
                    if value * 2 > modulus {
                        value -= modulus;
                    }
                    centered[lane] = value as i32;
                }
                // SAFETY: the input register contains exactly one i32 per result lane.
                let value =
                    from_i32(unsafe { std::mem::transmute::<[i32; $lanes], Integers>(centered) });
                let upper = round_pd::<{ _MM_FROUND_TO_NEAREST_INT | _MM_FROUND_NO_EXC }>(div(
                    value, split,
                ));
                let lower = fnmadd(upper, split, value);
                for (blocks, value) in [(&mut low, lower), (&mut high, upper)] {
                    // SAFETY: SIMD and array layouts have the same initialized f64 lanes.
                    let re = unsafe { std::mem::transmute::<Vector, [f64; $lanes]>(value) };
                    if i < n {
                        blocks.push(Block {
                            re,
                            im: [0.; $lanes],
                        });
                    } else {
                        blocks[(i - n) / $lanes].im = re;
                    }
                }
            }
            low.resize(n / $lanes, Block::default());
            high.resize(n / $lanes, Block::default());
            (low, high)
        }

        #[target_feature(enable = $feature)]
        fn dot_soa(a0: &mut [Block], a1: &mut [Block], b0: &mut [Block], b1: &[Block]) {
            let blocks = a0.len();
            with_roots(2 * blocks, |cache| {
                for i in 0..blocks {
                    let (cr, ci) = load(&b0[i]);
                    let (dr, di) = load(&b1[i]);
                    let mut c0r = splat(0.);
                    let mut c0i = splat(0.);
                    let mut c1r = splat(0.);
                    let mut c1i = splat(0.);
                    let mut c2r = splat(0.);
                    let mut c2i = splat(0.);
                    let w = eval_twiddle(cache, 1, blocks, i);
                    let wr = splat(w.re);
                    let wi = splat(w.im);
                    let cw = complex_mul(cr, ci, wr, wi);
                    let dw = complex_mul(dr, di, wr, wi);
                    for lane in 0..$lanes {
                        let (cr, ci) = (shift(cr, cw.0, lane), shift(ci, cw.1, lane));
                        let (dr, di) = (shift(dr, dw.0, lane), shift(di, dw.1, lane));
                        let ar = splat(a0[i].re[lane]);
                        let ai = splat(a0[i].im[lane]);
                        let br = splat(a1[i].re[lane]);
                        let bi = splat(a1[i].im[lane]);
                        multiply_accumulate(&mut c0r, &mut c0i, ar, ai, cr, ci);
                        multiply_accumulate(&mut c1r, &mut c1i, ar, ai, dr, di);
                        multiply_accumulate(&mut c1r, &mut c1i, br, bi, cr, ci);
                        multiply_accumulate(&mut c2r, &mut c2i, br, bi, dr, di);
                    }
                    store(&mut a0[i], c0r, c0i);
                    store(&mut a1[i], c1r, c1i);
                    store(&mut b0[i], c2r, c2i);
                }
            });
        }

        #[target_feature(enable = $feature)]
        pub fn convolve_mint<M>(a: Vec<MInt<M>>, b: Vec<MInt<M>>) -> Vec<MInt<M>>
        where
            M: MIntConvert + MIntConvert<u32>,
        {
            let len = a.len() + b.len() - 1;
            let n = len.next_power_of_two() / 2;
            let modulus = <M as MIntConvert<u32>>::mod_into() as i64;
            let split = (modulus as f64).sqrt() as i64 + 1;
            let (mut a0, mut a1) = split_coefficients(a, n, modulus, split);
            let (mut b0, mut b1) = split_coefficients(b, n, modulus, split);
            fft_soa(&mut a0);
            fft_soa(&mut a1);
            fft_soa(&mut b0);
            fft_soa(&mut b1);
            dot_soa(&mut a0, &mut a1, &mut b0, &b1);
            drop(b1);
            ifft_soa(&mut a0);
            ifft_soa(&mut a1);
            ifft_soa(&mut b0);
            let split2 = (split * split % modulus) as f64;
            let split = splat(split as f64);
            let split2 = splat(split2);
            let inverse = splat(1.0 / modulus as f64);
            let modulus = splat(modulus as f64);
            let mut result = vec![MInt::<M>::from(0u32); len];
            for (block, ((a0, a1), b0)) in a0.iter().zip(&a1).zip(&b0).enumerate() {
                let (a, b, c) = (load(a0), load(a1), load(b0));
                for (part, values) in [[a.0, b.0, c.0], [a.1, b.1, c.1]].into_iter().enumerate() {
                    let [a0, a1, b0] = values.map(|value| {
                        let value =
                            round_pd::<{ _MM_FROUND_TO_NEAREST_INT | _MM_FROUND_NO_EXC }>(value);
                        reduce_mod(value, modulus, inverse)
                    });
                    let value = fmadd(b0, split2, fmadd(a1, split, a0));
                    let value = reduce_mod(value, modulus, inverse);
                    let value = canonical(value, modulus);
                    for (lane, value) in round_i64(value).into_iter().enumerate() {
                        let i = block * $lanes + lane + part * n;
                        if i < len {
                            let value = value as u32;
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
    };
}
mod avx2 {
    use super::{
        MInt, MIntConvert, advise_huge_pages,
        partial_fft::{
            avx2::{
                Complex4 as Block, add, complex_mul, fft_soa, ifft_soa, load, mul,
                multiply_accumulate, shift, splat, store,
            },
            eval_twiddle, with_roots,
        },
    };
    use std::arch::x86_64::{
        __m128i as Integers, __m256d as Vector, _mm256_castpd_si256 as as_integer,
        _mm256_cvtepi32_pd as from_i32, _mm256_div_pd as div, _mm256_fmadd_pd as fmadd,
        _mm256_fnmadd_pd as fnmadd, _mm256_round_pd as round_pd, _mm256_sub_epi64 as sub_i64, *,
    };
    #[target_feature(enable = "avx2,fma")]
    fn canonical(v: Vector, modulus: Vector) -> Vector {
        _mm256_add_pd(
            v,
            _mm256_and_pd(_mm256_cmp_pd::<_CMP_LT_OQ>(v, splat(0.)), modulus),
        )
    }

    fft_products!("avx2,fma", 4);
}
mod avx512 {
    use super::{
        MInt, MIntConvert, advise_huge_pages,
        partial_fft::{
            avx512::{
                Complex8 as Block, add, complex_mul, fft_soa, ifft_soa, load, mul,
                multiply_accumulate, splat, store,
            },
            eval_twiddle, with_roots,
        },
    };
    use std::arch::x86_64::{
        __m256i as Integers, __m512d as Vector, _mm512_castpd_si512 as as_integer,
        _mm512_cvtepi32_pd as from_i32, _mm512_div_pd as div, _mm512_fmadd_pd as fmadd,
        _mm512_fnmadd_pd as fnmadd, _mm512_roundscale_pd as round_pd, _mm512_sub_epi64 as sub_i64,
        *,
    };
    #[target_feature(enable = "avx2,fma,avx512f")]
    fn canonical(v: Vector, modulus: Vector) -> Vector {
        _mm512_mask_add_pd(
            v,
            _mm512_cmp_pd_mask::<_CMP_LT_OQ>(v, splat(0.)),
            v,
            modulus,
        )
    }
    #[inline]
    #[target_feature(enable = "avx2,fma,avx512f")]
    fn shift(v: Vector, wrapped: Vector, lane: usize) -> Vector {
        let offsets = _mm512_setr_epi64(0, 1, 2, 3, 4, 5, 6, 7);
        let indices = _mm512_sub_epi64(offsets, _mm512_set1_epi64(lane as i64));
        _mm512_permutex2var_pd(v, indices, wrapped)
    }
    fft_products!("avx2,fma,avx512f", 8);
}
