#[cfg(target_arch = "x86_64")]
use std::arch::x86_64::*;

#[cfg(target_arch = "x86_64")]
macro_rules! search_bounds {
    (
        $value:ty, $signed:ty, $lanes:literal, $mask:ty, $shift:literal, $stride:literal,
        $set256:ident, $gt256:ident, $movemask:expr,
        $set512:ident, $lt512:ident, $gt512:ident, $features:literal,
        $(($lower:literal, $avx2:ident, $avx512:ident)),+
    ) => {$(
        #[target_feature(enable = "avx2")]
        #[inline]
        pub fn $avx2(values: &[$value; $lanes], key: $value) -> usize {
            let sign = $set256(<$signed>::MIN);
            let key = _mm256_xor_si256($set256(key as $signed), sign);
            let (low, high) = {
                // SAFETY: the array contains two full vectors. Unaligned loads are supported.
                unsafe {
                    let p = values.as_ptr();
                    (_mm256_loadu_si256(p.cast()), _mm256_loadu_si256(p.add($lanes / 2).cast()))
                }
            };
            let compare = |values| {
                let values = _mm256_xor_si256(values, sign);
                let mask = if $lower { $gt256(key, values) } else { $gt256(values, key) };
                ($movemask)(mask) as u32 as $mask
            };
            let mask = compare(low) | (compare(high) << $shift);
            let mask = if $lower { !mask } else { mask };
            mask.trailing_zeros() as usize / $stride
        }

        #[target_feature(enable = $features)]
        #[inline]
        pub fn $avx512(values: &[$value; $lanes], key: $value) -> usize {
            // SAFETY: the array contains a full vector. The load permits unaligned addresses.
            let values = unsafe { _mm512_loadu_si512(values.as_ptr().cast()) };
            let key = $set512(key as $signed);
            let mask = if $lower { !$lt512(values, key) } else { $gt512(values, key) };
            mask.trailing_zeros() as usize
        }
    )+};
}

#[cfg(target_arch = "x86_64")]
search_bounds!(
    u16,
    i16,
    32,
    u64,
    32,
    2,
    _mm256_set1_epi16,
    _mm256_cmpgt_epi16,
    _mm256_movemask_epi8,
    _mm512_set1_epi16,
    _mm512_cmplt_epu16_mask,
    _mm512_cmpgt_epu16_mask,
    "avx512f,avx512bw",
    (true, first_ge_u16x32_avx2, first_ge_u16x32_avx512),
    (false, first_gt_u16x32_avx2, first_gt_u16x32_avx512)
);
#[cfg(target_arch = "x86_64")]
search_bounds!(
    u32,
    i32,
    16,
    u16,
    8,
    1,
    _mm256_set1_epi32,
    _mm256_cmpgt_epi32,
    |x| _mm256_movemask_ps(_mm256_castsi256_ps(x)),
    _mm512_set1_epi32,
    _mm512_cmplt_epu32_mask,
    _mm512_cmpgt_epu32_mask,
    "avx512f",
    (true, first_ge_u32x16_avx2, first_ge_u32x16_avx512),
    (false, first_gt_u32x16_avx2, first_gt_u32x16_avx512)
);
#[cfg(target_arch = "x86_64")]
search_bounds!(
    u64,
    i64,
    8,
    u8,
    4,
    1,
    _mm256_set1_epi64x,
    _mm256_cmpgt_epi64,
    |x| _mm256_movemask_pd(_mm256_castsi256_pd(x)),
    _mm512_set1_epi64,
    _mm512_cmplt_epu64_mask,
    _mm512_cmpgt_epu64_mask,
    "avx512f",
    (true, first_ge_u64x8_avx2, first_ge_u64x8_avx512),
    (false, first_gt_u64x8_avx2, first_gt_u64x8_avx512)
);

#[cfg(target_arch = "x86_64")]
macro_rules! add_suffix {
    (
        $avx2:ident, $avx512:ident, $value:ty, $signed:ty, $block:literal, $half:literal,
        $mask:ty, $set256:ident, $gt256:ident, $add256:ident,
        $set512:ident, $add512:ident;
        $(($chunk:ident, $base:literal, $lanes:expr)),+
    ) => {
        #[target_feature(enable = "avx2")]
        #[inline]
        pub fn $avx2(values: &mut [$value; $block], index: usize, delta: $value) {
            let index = $set256(index as $signed - 1);
            let delta = $set256(delta as $signed);
            $(let $chunk = _mm256_and_si256(delta, $gt256($lanes, index));)+
            // SAFETY: each base identifies one full vector of the array.
            unsafe {
                let p = values.as_mut_ptr();
                $(let $chunk = $add256(_mm256_loadu_si256(p.add($base).cast()), $chunk);)+
                $(_mm256_storeu_si256(p.add($base).cast(), $chunk);)+
            }
        }

        #[target_feature(enable = "avx512f")]
        #[inline]
        pub fn $avx512(values: &mut [$value; $block], index: usize, delta: $value) {
            let mask = u32::from(u16::MAX) << index;
            let delta = $set512(delta as $signed);
            for base in (0..$block).step_by(2 * $half) {
                // SAFETY: each iteration accesses one full vector of the array.
                unsafe {
                    let p = values.as_mut_ptr().add(base).cast();
                    let old = _mm512_loadu_si512(p);
                    _mm512_storeu_si512(p, $add512(old, (mask >> base) as $mask, old, delta));
                }
            }
        }
    };
}

#[cfg(target_arch = "x86_64")]
add_suffix!(
    add_suffix_u32x16_avx2,
    add_suffix_u32x16_avx512,
    u32,
    i32,
    16,
    8,
    u16,
    _mm256_set1_epi32,
    _mm256_cmpgt_epi32,
    _mm256_add_epi32,
    _mm512_set1_epi32,
    _mm512_mask_add_epi32;
    (lo, 0, _mm256_setr_epi32(0, 1, 2, 3, 4, 5, 6, 7)),
    (hi, 8, _mm256_setr_epi32(8, 9, 10, 11, 12, 13, 14, 15))
);
#[cfg(target_arch = "x86_64")]
add_suffix!(
    add_suffix_u64x8_avx2,
    add_suffix_u64x8_avx512,
    u64,
    i64,
    8,
    4,
    u8,
    _mm256_set1_epi64x,
    _mm256_cmpgt_epi64,
    _mm256_add_epi64,
    _mm512_set1_epi64,
    _mm512_mask_add_epi64;
    (lo, 0, _mm256_setr_epi64x(0, 1, 2, 3)),
    (hi, 4, _mm256_setr_epi64x(4, 5, 6, 7))
);
#[cfg(target_arch = "x86_64")]
add_suffix!(
    add_suffix_u64x16_avx2,
    add_suffix_u64x16_avx512,
    u64,
    i64,
    16,
    4,
    u8,
    _mm256_set1_epi64x,
    _mm256_cmpgt_epi64,
    _mm256_add_epi64,
    _mm512_set1_epi64,
    _mm512_mask_add_epi64;
    (x0, 0, _mm256_setr_epi64x(0, 1, 2, 3)),
    (x1, 4, _mm256_setr_epi64x(4, 5, 6, 7)),
    (x2, 8, _mm256_setr_epi64x(8, 9, 10, 11)),
    (x3, 12, _mm256_setr_epi64x(12, 13, 14, 15))
);

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
#[inline]
pub fn max_index_u32x16_avx2(values: &[u32; 16]) -> usize {
    // SAFETY: the array contains two full vectors. Unaligned loads are supported.
    let (low, high) = unsafe {
        (
            _mm256_loadu_si256(values.as_ptr().cast()),
            _mm256_loadu_si256(values.as_ptr().add(8).cast()),
        )
    };
    let mut maximum = _mm256_max_epu32(low, high);
    maximum = _mm256_max_epu32(maximum, _mm256_permute2x128_si256::<0x01>(maximum, maximum));
    maximum = _mm256_max_epu32(maximum, _mm256_shuffle_epi32::<0x4e>(maximum));
    maximum = _mm256_max_epu32(maximum, _mm256_shuffle_epi32::<0xb1>(maximum));
    let maximum = _mm256_set1_epi32(_mm256_extract_epi32::<0>(maximum));
    let low = _mm256_movemask_ps(_mm256_castsi256_ps(_mm256_cmpeq_epi32(low, maximum)));
    let high = _mm256_movemask_ps(_mm256_castsi256_ps(_mm256_cmpeq_epi32(high, maximum)));
    ((low as u32 | ((high as u32) << 8)) as u16).trailing_zeros() as usize
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx512f")]
#[inline]
pub fn max_index_u32x16_avx512(values: &[u32; 16]) -> usize {
    // SAFETY: the array contains a full vector. The load permits unaligned addresses.
    let values = unsafe { _mm512_loadu_si512(values.as_ptr().cast()) };
    let maximum = _mm512_set1_epi32(_mm512_reduce_max_epu32(values) as i32);
    _mm512_cmpeq_epi32_mask(values, maximum).trailing_zeros() as usize
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
#[inline]
fn max_epu64(left: __m256i, right: __m256i) -> __m256i {
    let sign = _mm256_set1_epi64x(i64::MIN);
    let greater = _mm256_cmpgt_epi64(_mm256_xor_si256(left, sign), _mm256_xor_si256(right, sign));
    _mm256_blendv_epi8(right, left, greater)
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
#[inline]
pub fn max_index_u64x8_avx2(values: &[u64; 8]) -> usize {
    let sign = _mm256_set1_epi64x(i64::MIN);
    // SAFETY: the array contains two full vectors. Unaligned loads are supported.
    let (low, high) = unsafe {
        (
            _mm256_xor_si256(_mm256_loadu_si256(values.as_ptr().cast()), sign),
            _mm256_xor_si256(_mm256_loadu_si256(values.as_ptr().add(4).cast()), sign),
        )
    };
    let mut maximum = max_i64x4(low, high);
    maximum = max_i64x4(maximum, _mm256_permute4x64_epi64::<0x4e>(maximum));
    maximum = max_i64x4(maximum, _mm256_permute4x64_epi64::<0xb1>(maximum));
    let low = _mm256_movemask_pd(_mm256_castsi256_pd(_mm256_cmpeq_epi64(low, maximum)));
    let high = _mm256_movemask_pd(_mm256_castsi256_pd(_mm256_cmpeq_epi64(high, maximum)));
    ((low as u32 | ((high as u32) << 4)) as u8).trailing_zeros() as usize
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx512f")]
#[inline]
pub fn max_index_u64x8_avx512(values: &[u64; 8]) -> usize {
    // SAFETY: the array contains a full vector. The load permits unaligned addresses.
    let values = unsafe { _mm512_loadu_si512(values.as_ptr().cast()) };
    let maximum = _mm512_set1_epi64(_mm512_reduce_max_epu64(values) as i64);
    _mm512_cmpeq_epi64_mask(values, maximum).trailing_zeros() as usize
}

#[cfg(target_arch = "x86_64")]
macro_rules! max_index_u128 {
    ($name:ident, $features:literal, $max:ident) => {
        #[target_feature(enable = $features)]
        #[inline]
        pub fn $name(low: &[u64; 4], high: &[u64; 4]) -> usize {
            // SAFETY: each half of the split block contains a full vector.
            let (low, high) = unsafe {
                (
                    _mm256_loadu_si256(low.as_ptr().cast()),
                    _mm256_loadu_si256(high.as_ptr().cast()),
                )
            };
            let mut maximum_high = high;
            maximum_high = $max(maximum_high, _mm256_permute4x64_epi64::<0x4e>(maximum_high));
            maximum_high = $max(maximum_high, _mm256_permute4x64_epi64::<0xb1>(maximum_high));
            let high_equal = _mm256_cmpeq_epi64(high, maximum_high);
            let high_mask = _mm256_movemask_pd(_mm256_castsi256_pd(high_equal)) as u32;
            if high_mask.is_power_of_two() {
                return high_mask.trailing_zeros() as usize;
            }
            let mut maximum_low = _mm256_and_si256(low, high_equal);
            maximum_low = $max(maximum_low, _mm256_permute4x64_epi64::<0x4e>(maximum_low));
            maximum_low = $max(maximum_low, _mm256_permute4x64_epi64::<0xb1>(maximum_low));
            let both = _mm256_and_si256(high_equal, _mm256_cmpeq_epi64(low, maximum_low));
            _mm256_movemask_pd(_mm256_castsi256_pd(both)).trailing_zeros() as usize
        }
    };
}

#[cfg(target_arch = "x86_64")]
max_index_u128!(max_index_u128x4_avx2, "avx2", max_epu64);
#[cfg(target_arch = "x86_64")]
max_index_u128!(
    max_index_u128x4_avx512,
    "avx512f,avx512vl",
    _mm256_max_epu64
);

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
#[inline]
fn range_mask_i32x8(start: usize, end: usize, offset: i32) -> __m256i {
    let lanes = _mm256_setr_epi32(
        offset,
        offset + 1,
        offset + 2,
        offset + 3,
        offset + 4,
        offset + 5,
        offset + 6,
        offset + 7,
    );
    _mm256_and_si256(
        _mm256_cmpgt_epi32(lanes, _mm256_set1_epi32(start as i32 - 1)),
        _mm256_cmpgt_epi32(_mm256_set1_epi32(end as i32), lanes),
    )
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
#[inline]
fn min_i64x4(left: __m256i, right: __m256i) -> __m256i {
    _mm256_blendv_epi8(left, right, _mm256_cmpgt_epi64(left, right))
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
#[inline]
fn max_i64x4(left: __m256i, right: __m256i) -> __m256i {
    _mm256_blendv_epi8(right, left, _mm256_cmpgt_epi64(left, right))
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
#[inline]
fn range_mask_i64x4(start: usize, end: usize, offset: i64) -> __m256i {
    let lanes = _mm256_setr_epi64x(offset, offset + 1, offset + 2, offset + 3);
    _mm256_and_si256(
        _mm256_cmpgt_epi64(lanes, _mm256_set1_epi64x(start as i64 - 1)),
        _mm256_cmpgt_epi64(_mm256_set1_epi64x(end as i64), lanes),
    )
}

#[cfg(target_arch = "x86_64")]
macro_rules! reduce_block {
    (
        $all256:ident, $range256:ident, $all512:ident, $range512:ident,
        $value:ty, $lanes:literal, $mask:ty, $unit:expr, $set256:ident, $range_mask256:ident,
        $combine256:ident, $shuffle256:expr, $extract256:ident,
        $reduce512:ident, $reduce_mask512:ident
    ) => {
        #[target_feature(enable = "avx2")]
        #[inline]
        pub fn $all256(values: &[$value; $lanes]) -> $value {
            // SAFETY: the array contains two full vectors. Unaligned loads are supported.
            let (low, high) = unsafe {
                let p = values.as_ptr();
                (
                    _mm256_loadu_si256(p.cast()),
                    _mm256_loadu_si256(p.add($lanes / 2).cast()),
                )
            };
            let v = $combine256(low, high);
            $extract256::<0>(($shuffle256)(v))
        }

        #[target_feature(enable = "avx2")]
        #[inline]
        pub fn $range256(values: &[$value; $lanes], start: usize, end: usize) -> $value {
            let unit = $set256($unit);
            // SAFETY: the array contains two full vectors. Unaligned loads are supported.
            let (low, high) = unsafe {
                let p = values.as_ptr();
                (
                    _mm256_loadu_si256(p.cast()),
                    _mm256_loadu_si256(p.add($lanes / 2).cast()),
                )
            };
            let low = _mm256_blendv_epi8(unit, low, $range_mask256(start, end, 0));
            let high = _mm256_blendv_epi8(unit, high, $range_mask256(start, end, $lanes / 2));
            let v = $combine256(low, high);
            $extract256::<0>(($shuffle256)(v))
        }

        #[target_feature(enable = "avx512f")]
        #[inline]
        pub fn $all512(values: &[$value; $lanes]) -> $value {
            // SAFETY: the array contains a full vector. The load permits unaligned addresses.
            $reduce512(unsafe { _mm512_loadu_si512(values.as_ptr().cast()) })
        }

        #[target_feature(enable = "avx512f")]
        #[inline]
        pub fn $range512(values: &[$value; $lanes], start: usize, end: usize) -> $value {
            let mask = (((1u32 << end) - 1) ^ ((1u32 << start) - 1)) as $mask;
            // SAFETY: the array contains a full vector. The load permits unaligned addresses.
            $reduce_mask512(mask, unsafe { _mm512_loadu_si512(values.as_ptr().cast()) })
        }
    };
}

#[cfg(target_arch = "x86_64")]
macro_rules! reduce_i32 {
    ($combine:ident, $value:ident) => {{
        let value = $combine($value, _mm256_permute2x128_si256::<0x01>($value, $value));
        let value = $combine(value, _mm256_shuffle_epi32::<0x4e>(value));
        $combine(value, _mm256_shuffle_epi32::<0xb1>(value))
    }};
}
#[cfg(target_arch = "x86_64")]
macro_rules! reduce_i64 {
    ($combine:ident, $value:ident) => {{
        let value = $combine($value, _mm256_permute4x64_epi64::<0x4e>($value));
        $combine(value, _mm256_permute4x64_epi64::<0xb1>(value))
    }};
}

#[cfg(target_arch = "x86_64")]
reduce_block!(
    minimum_i32x16_avx2,
    minimum_range_i32x16_avx2,
    minimum_i32x16_avx512,
    minimum_range_i32x16_avx512,
    i32,
    16,
    u16,
    i32::MAX,
    _mm256_set1_epi32,
    range_mask_i32x8,
    _mm256_min_epi32,
    |v| reduce_i32!(_mm256_min_epi32, v),
    _mm256_extract_epi32,
    _mm512_reduce_min_epi32,
    _mm512_mask_reduce_min_epi32
);
#[cfg(target_arch = "x86_64")]
reduce_block!(
    maximum_i32x16_avx2,
    maximum_range_i32x16_avx2,
    maximum_i32x16_avx512,
    maximum_range_i32x16_avx512,
    i32,
    16,
    u16,
    i32::MIN,
    _mm256_set1_epi32,
    range_mask_i32x8,
    _mm256_max_epi32,
    |v| reduce_i32!(_mm256_max_epi32, v),
    _mm256_extract_epi32,
    _mm512_reduce_max_epi32,
    _mm512_mask_reduce_max_epi32
);
#[cfg(target_arch = "x86_64")]
reduce_block!(
    sum_i32x16_avx2,
    sum_range_i32x16_avx2,
    sum_i32x16_avx512,
    sum_range_i32x16_avx512,
    i32,
    16,
    u16,
    0,
    _mm256_set1_epi32,
    range_mask_i32x8,
    _mm256_add_epi32,
    |v| reduce_i32!(_mm256_add_epi32, v),
    _mm256_extract_epi32,
    _mm512_reduce_add_epi32,
    _mm512_mask_reduce_add_epi32
);
#[cfg(target_arch = "x86_64")]
reduce_block!(
    minimum_i64x8_avx2,
    minimum_range_i64x8_avx2,
    minimum_i64x8_avx512,
    minimum_range_i64x8_avx512,
    i64,
    8,
    u8,
    i64::MAX,
    _mm256_set1_epi64x,
    range_mask_i64x4,
    min_i64x4,
    |v| reduce_i64!(min_i64x4, v),
    _mm256_extract_epi64,
    _mm512_reduce_min_epi64,
    _mm512_mask_reduce_min_epi64
);
#[cfg(target_arch = "x86_64")]
reduce_block!(
    maximum_i64x8_avx2,
    maximum_range_i64x8_avx2,
    maximum_i64x8_avx512,
    maximum_range_i64x8_avx512,
    i64,
    8,
    u8,
    i64::MIN,
    _mm256_set1_epi64x,
    range_mask_i64x4,
    max_i64x4,
    |v| reduce_i64!(max_i64x4, v),
    _mm256_extract_epi64,
    _mm512_reduce_max_epi64,
    _mm512_mask_reduce_max_epi64
);
#[cfg(target_arch = "x86_64")]
reduce_block!(
    sum_i64x8_avx2,
    sum_range_i64x8_avx2,
    sum_i64x8_avx512,
    sum_range_i64x8_avx512,
    i64,
    8,
    u8,
    0,
    _mm256_set1_epi64x,
    range_mask_i64x4,
    _mm256_add_epi64,
    |v| reduce_i64!(_mm256_add_epi64, v),
    _mm256_extract_epi64,
    _mm512_reduce_add_epi64,
    _mm512_mask_reduce_add_epi64
);

#[cfg(all(test, target_arch = "x86_64"))]
mod tests {
    use super::*;

    #[test]
    fn test_full_block_endpoints() {
        macro_rules! check {
            ($suffix:ident, $reduce:ident) => {{
                let mut data = [u64::MAX; 16];
                // SAFETY: the caller branch detects this function's target features.
                unsafe { $suffix(&mut data, 16, 2) };
                assert_eq!(data, [u64::MAX; 16]);
                // SAFETY: the caller branch detects this function's target features.
                unsafe { $suffix(&mut data, 0, 2) };
                assert_eq!(data, [1; 16]);
                // SAFETY: the caller branch detects this function's target features.
                let (first, last) = unsafe {
                    (
                        $reduce(&[i32::MIN; 16], 0, 0),
                        $reduce(&[i32::MIN; 16], 16, 16),
                    )
                };
                assert_eq!((first, last), (i32::MAX, i32::MAX));
            }};
        }
        if is_x86_feature_detected!("avx2") {
            check!(add_suffix_u64x16_avx2, minimum_range_i32x16_avx2);
        }
        if is_x86_feature_detected!("avx512f") {
            check!(add_suffix_u64x16_avx512, minimum_range_i32x16_avx512);
        }
    }
}
