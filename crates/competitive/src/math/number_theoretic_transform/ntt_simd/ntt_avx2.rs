use super::montgomery_simd::{
    add_mod_256 as add_mod, montgomery_mul_256 as mul, montgomery_mul_256_canon as mul_canon,
    sub_mod_256 as sub_mod,
};
use super::*;
use std::arch::x86_64::{
    __m256i as Vector, _mm256_loadu_si256 as load, _mm256_min_epu32 as min,
    _mm256_set1_epi32 as splat, _mm256_shuffle_epi32 as shuffle, _mm256_storeu_si256 as store,
    _mm256_sub_epi32 as sub, _mm256_unpacklo_epi64 as unpack_low,
};

#[target_feature(enable = "avx2")]
pub unsafe fn pointwise_multiply_add<M>(sum: &mut [MInt<M>], f: &[MInt<M>], g: &[MInt<M>])
where
    M: Montgomery32NttModulus,
{
    let r_vec = splat(M::R as i32);
    let mod_vec = splat(M::MOD as i32);
    let mut i = 0;
    while i + 8 <= sum.len() {
        let s = unsafe { load(sum.as_ptr().add(i).cast()) };
        let f = unsafe { load(f.as_ptr().add(i).cast()) };
        let g = unsafe { load(g.as_ptr().add(i).cast()) };
        let product = mul_canon(f, g, r_vec, mod_vec);
        unsafe { store(sum.as_mut_ptr().add(i).cast(), add_mod(s, product, mod_vec)) };
        i += 8;
    }
    while i < sum.len() {
        sum[i] += f[i] * g[i];
        i += 1;
    }
}

#[inline]
#[target_feature(enable = "avx2")]
unsafe fn load_step(p: *const u32, step: usize) -> __m256i {
    if step == 4 {
        _mm256_castsi128_si256(unsafe { _mm_loadu_si128(p.cast()) })
    } else {
        unsafe { _mm256_loadu_si256(p.cast()) }
    }
}
#[inline]
#[target_feature(enable = "avx2")]
unsafe fn store_step(p: *mut u32, value: __m256i, step: usize) {
    if step == 4 {
        unsafe { _mm_storeu_si128(p.cast(), _mm256_castsi256_si128(value)) };
    } else {
        unsafe { _mm256_storeu_si256(p.cast(), value) };
    }
}

#[target_feature(enable = "avx2")]
pub fn ntt_four_avx2<M, const INVERSE: bool>(a: &mut [u32])
where
    M: Montgomery32NttModulus,
{
    let rates = &const {
        let info = M::INFO;
        let (roots, rates) = if INVERSE {
            (info.inv_root, info.inv_rate3_packed)
        } else {
            (info.root, info.rate3_packed)
        };
        let mut result = [[0u32; 4]; 32];
        let mut i = 0;
        while i < 32 {
            let r = mod_mul(rates[i][1], roots[3], M::MOD, M::R);
            let r2 = mod_mul(r, r, M::MOD, M::R);
            result[i] = [M::N1, r, r2, mod_mul(r2, r, M::MOD, M::R)];
            i += 1;
        }
        result
    };
    let r = _mm256_set1_epi32(M::R as i32);
    let modulus = _mm256_set1_epi32(M::MOD as i32);
    let mut twiddle = four_twiddle::<M, INVERSE>();
    for (s, a) in a.as_chunks_mut::<8>().0.iter_mut().enumerate() {
        let x = unsafe { _mm256_loadu_si256(a.as_ptr().cast()) };
        let value = transform_four::<M, INVERSE>(x, twiddle);
        unsafe { _mm256_storeu_si256(a.as_mut_ptr().cast(), value) };
        let rate = &rates[s.trailing_ones() as usize + 1];
        let rate = _mm256_broadcastsi128_si256(unsafe { _mm_loadu_si128(rate.as_ptr().cast()) });
        twiddle = montgomery_simd::montgomery_mul_256(twiddle, rate, r, modulus);
    }
}

#[inline]
#[target_feature(enable = "avx2")]
pub fn four_twiddle<M, const INVERSE: bool>() -> Vector
where
    M: Montgomery32NttModulus,
{
    let roots = if INVERSE {
        &M::INFO.inv_root
    } else {
        &M::INFO.root
    };
    let one = M::N1 as i32;
    _mm256_setr_epi32(
        one,
        one,
        one,
        one,
        one,
        roots[3] as i32,
        roots[2] as i32,
        M::mod_mul(roots[2], roots[3]) as i32,
    )
}

#[inline]
fn expand_eight(x: __m256i) -> Vector {
    x
}

#[inline]
#[target_feature(enable = "avx2")]
fn blend_odd(x: Vector, y: Vector) -> Vector {
    _mm256_blend_epi32::<0xaa>(x, y)
}

#[inline]
#[target_feature(enable = "avx2")]
fn butterfly_halves(x: Vector, modulus2: Vector) -> Vector {
    let y = _mm256_permute2x128_si256::<1>(x, x);
    let sum = add_mod(x, y, modulus2);
    let diff = sub_mod(x, y, modulus2);
    _mm256_permute2x128_si256::<0x20>(sum, diff)
}
ntt_kernel!("avx2", 8, 4);
