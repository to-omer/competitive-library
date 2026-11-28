use super::Montgomery;
use super::montgomery_simd::{add_mod_256 as add_mod, montgomery_mul_256_canon as montgomery_mul};
use std::arch::x86_64::{
    _mm256_add_epi32 as add32, _mm256_add_epi64 as add64, _mm256_blendv_epi8 as blend,
    _mm256_loadu_si256 as load, _mm256_min_epu32 as min32, _mm256_mul_epu32 as mul32,
    _mm256_permutevar8x32_epi32 as permute, _mm256_set1_epi32 as splat32,
    _mm256_set1_epi64x as splat64, _mm256_setzero_si256 as zero, _mm256_storeu_si256 as store,
    _mm256_sub_epi32 as sub32, *,
};

const DISTANCES: [usize; 3] = [1, 2, 4];
type Vector = __m256i;

recurrence_kernels!("avx2");

#[target_feature(enable = "avx2")]
pub unsafe fn integrate(values: &mut [u32], reciprocals: &[u32], ring: Montgomery) {
    for (x, y) in values
        .as_chunks_mut::<8>()
        .0
        .iter_mut()
        .zip(reciprocals.as_chunks::<8>().0)
    {
        unsafe {
            let value = _mm256_loadu_si256(x.as_ptr().cast());
            let scale = _mm256_loadu_si256(y.as_ptr().cast());
            let coefficient = multiply(ring, value, scale);
            _mm256_storeu_si256(x.as_mut_ptr().cast(), coefficient);
        }
    }
}

#[target_feature(enable = "avx2")]
unsafe fn load_block(ptr: *const u32) -> [__m256i; 4] {
    std::array::from_fn(|k| unsafe {
        _mm256_cvtepu32_epi64(_mm_loadu_si128(ptr.add(4 * k).cast()))
    })
}

#[target_feature(enable = "avx2")]
unsafe fn load_far(ptr: *const u32) -> [Vector; 4] {
    let lo = unsafe { load(ptr.cast()) };
    let hi = unsafe { load(ptr.add(8).cast()) };
    [
        lo,
        _mm256_srli_epi64::<32>(lo),
        hi,
        _mm256_srli_epi64::<32>(hi),
    ]
}

#[target_feature(enable = "avx2")]
fn pack_far(lo: Vector, hi: Vector) -> Vector {
    _mm256_or_si256(lo, _mm256_slli_epi64::<32>(hi))
}

#[target_feature(enable = "avx2")]
fn pack_u32(lo: __m256i, hi: __m256i) -> __m256i {
    let pairs = _mm256_shuffle_ps::<0x88>(_mm256_castsi256_ps(lo), _mm256_castsi256_ps(hi));
    _mm256_permute4x64_epi64::<0xd8>(_mm256_castps_si256(pairs))
}

#[target_feature(enable = "avx2")]
fn reduce_sum(mut sum: __m256i, modulus: __m256i, inverse: __m256i, wide: bool) -> __m256i {
    // With at most 16 products the high word is below 4p; removing 2p leaves room for the carry.
    if wide {
        let high = _mm256_srli_epi64::<32>(sum);
        let twice = _mm256_add_epi32(modulus, modulus);
        let high = _mm256_min_epu32(high, _mm256_sub_epi32(high, twice));
        sum = _mm256_blend_epi32::<0xaa>(sum, _mm256_slli_epi64::<32>(high));
    }
    let correction = _mm256_mul_epu32(sum, inverse);
    _mm256_srli_epi64::<32>(_mm256_add_epi64(sum, _mm256_mul_epu32(correction, modulus)))
}

#[target_feature(enable = "avx2")]
fn broadcast(group: Vector, i: usize) -> Vector {
    match i {
        0 => _mm256_permute4x64_epi64::<0x00>(group),
        1 => _mm256_permute4x64_epi64::<0x55>(group),
        2 => _mm256_permute4x64_epi64::<0xaa>(group),
        _ => _mm256_permute4x64_epi64::<0xff>(group),
    }
}

#[target_feature(enable = "avx2")]
fn lane_indices() -> Vector {
    _mm256_setr_epi32(0, 1, 2, 3, 4, 5, 6, 7)
}

#[target_feature(enable = "avx2")]
fn shift(n: usize) -> (Vector, Vector) {
    let lanes = lane_indices();
    let index = sub32(lanes, splat32(n as i32));
    (index, _mm256_cmpgt_epi32(index, splat32(-1)))
}

#[target_feature(enable = "avx2")]
fn masked_permute(v: Vector, index: Vector, mask: Vector) -> Vector {
    _mm256_and_si256(mask, permute(v, index))
}
