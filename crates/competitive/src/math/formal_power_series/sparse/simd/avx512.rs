use super::montgomery_simd::{add_mod_512 as add_mod, montgomery_mul_512_canon as montgomery_mul};
use super::{Montgomery, montgomery_simd};
use std::arch::x86_64::{
    _mm512_add_epi32 as add32, _mm512_add_epi64 as add64, _mm512_loadu_si512 as load,
    _mm512_min_epu32 as min32, _mm512_mul_epu32 as mul32, _mm512_set1_epi32 as splat32,
    _mm512_set1_epi64 as splat64, _mm512_setzero_si512 as zero, _mm512_storeu_si512 as store,
    _mm512_sub_epi32 as sub32, *,
};

const DISTANCES: [usize; 4] = [1, 2, 4, 8];
type Vector = __m512i;

recurrence_kernels!("avx512f,avx512dq,avx512cd,avx512bw,avx512vl");

#[target_feature(enable = "avx512f,avx512dq,avx512cd,avx512bw,avx512vl")]
unsafe fn load_block(ptr: *const u32) -> [Vector; 2] {
    std::array::from_fn(|k| unsafe {
        _mm512_cvtepu32_epi64(_mm256_loadu_si256(ptr.add(k * 8).cast()))
    })
}

#[target_feature(enable = "avx512f,avx512dq,avx512cd,avx512bw,avx512vl")]
unsafe fn load_far(ptr: *const u32) -> [Vector; 2] {
    let v = unsafe { load(ptr.cast()) };
    [v, _mm512_srli_epi64::<32>(v)]
}

#[target_feature(enable = "avx512f,avx512dq,avx512cd,avx512bw,avx512vl")]
fn pack_far(lo: Vector, hi: Vector) -> Vector {
    _mm512_or_si512(lo, _mm512_slli_epi64::<32>(hi))
}

#[target_feature(enable = "avx512f,avx512dq,avx512cd,avx512bw,avx512vl")]
fn pack_u32(lo: Vector, hi: Vector) -> Vector {
    _mm512_permutex2var_epi32(
        lo,
        _mm512_setr_epi32(0, 2, 4, 6, 8, 10, 12, 14, 16, 18, 20, 22, 24, 26, 28, 30),
        hi,
    )
}

#[target_feature(enable = "avx512f,avx512dq,avx512cd,avx512bw,avx512vl")]
fn reduce_sum(mut sum: Vector, modulus: Vector, inverse: Vector, wide: bool) -> Vector {
    if wide {
        let offset = _mm512_slli_epi64::<33>(modulus);
        sum = _mm512_min_epu64(sum, _mm512_sub_epi64(sum, offset));
    }
    let correction = unsafe { montgomery_simd::mul_epu32_512(sum, inverse) };
    _mm512_srli_epi64::<32>(_mm512_add_epi64(sum, _mm512_mul_epu32(correction, modulus)))
}

#[target_feature(enable = "avx512f,avx512dq,avx512cd,avx512bw,avx512vl")]
fn broadcast(group: Vector, i: usize) -> Vector {
    _mm512_permutexvar_epi64(splat64(i as i64), group)
}

#[target_feature(enable = "avx512f,avx512dq,avx512cd,avx512bw,avx512vl")]
fn lane_indices() -> Vector {
    _mm512_setr_epi32(0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15)
}

#[target_feature(enable = "avx512f,avx512dq,avx512cd,avx512bw,avx512vl")]
fn shift(n: usize) -> (Vector, u16) {
    let lanes = lane_indices();
    (
        sub32(lanes, splat32(n as i32)),
        u16::MAX.checked_shl(n as u32).unwrap_or(0),
    )
}

#[target_feature(enable = "avx512f,avx512dq,avx512cd,avx512bw,avx512vl")]
fn permute(v: Vector, index: Vector) -> Vector {
    _mm512_permutexvar_epi32(index, v)
}

#[target_feature(enable = "avx512f,avx512dq,avx512cd,avx512bw,avx512vl")]
fn masked_permute(v: Vector, index: Vector, mask: u16) -> Vector {
    _mm512_maskz_permutexvar_epi32(mask, index, v)
}

#[target_feature(enable = "avx512f,avx512dq,avx512cd,avx512bw,avx512vl")]
fn blend(a: Vector, b: Vector, mask: u16) -> Vector {
    _mm512_mask_blend_epi32(mask, a, b)
}
