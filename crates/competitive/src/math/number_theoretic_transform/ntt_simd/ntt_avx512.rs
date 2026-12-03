use super::montgomery_simd::{
    add_mod_512 as add_mod, montgomery_mul_512 as mul, montgomery_mul_512_canon as mul_canon,
    sub_mod_512 as sub_mod,
};
use super::*;
use std::arch::x86_64::{
    __m512i as Vector, _mm512_broadcast_i64x4 as expand_eight, _mm512_loadu_si512 as load,
    _mm512_min_epu32 as min, _mm512_set1_epi32 as splat, _mm512_shuffle_epi32 as shuffle,
    _mm512_storeu_si512 as store, _mm512_sub_epi32 as sub, _mm512_unpacklo_epi64 as unpack_low,
};

#[inline]
#[target_feature(enable = "avx512f")]
unsafe fn load_step(p: *const u32, _: usize) -> Vector {
    unsafe { load(p.cast()) }
}

#[inline]
#[target_feature(enable = "avx512f")]
unsafe fn store_step(p: *mut u32, value: Vector, _: usize) {
    unsafe { store(p.cast(), value) };
}

#[inline]
#[target_feature(enable = "avx512f")]
fn blend_odd(x: Vector, y: Vector) -> Vector {
    _mm512_mask_blend_epi32(0xaaaa, x, y)
}

#[inline]
#[target_feature(enable = "avx512f")]
fn butterfly_halves(x: Vector, modulus2: Vector) -> Vector {
    let y = _mm512_shuffle_i32x4::<0xb1>(x, x);
    let sum = add_mod(x, y, modulus2);
    let diff = sub_mod(x, y, modulus2);
    _mm512_mask_blend_epi32(0xf0f0, sum, _mm512_shuffle_i32x4::<0xb1>(diff, diff))
}
ntt_kernel!("avx512f,avx512dq,avx512cd,avx512bw,avx512vl", 16, 2);
