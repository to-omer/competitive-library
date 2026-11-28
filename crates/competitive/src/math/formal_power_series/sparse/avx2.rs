use super::{FormalPowerSeriesCoefficient, MIntConvert, Recurrence, montgomery_simd};
use std::arch::x86_64::*;

impl<T, const DIVIDE: bool, const INTEGRATE: bool, const LINEAR: bool>
    Recurrence<T, DIVIDE, INTEGRATE, LINEAR>
where
    T: FormalPowerSeriesCoefficient,
{
    pub fn packed_recurrence(&self, len: usize, initial: &T) -> Vec<T> {
        let modulus = <T::Base as MIntConvert<usize>>::mod_into() as u32;
        let mut inverse = modulus;
        for _ in 0..5 {
            inverse = inverse.wrapping_mul(2u32.wrapping_sub(inverse.wrapping_mul(modulus)));
        }
        let ring = Montgomery {
            modulus,
            neg_inverse: inverse.wrapping_neg(),
        };
        let mont = |x: &T| ring.encode(x.clone().into());
        let mut reciprocals = if DIVIDE || INTEGRATE {
            unsafe { batch_reciprocals(len, ring, |i| mont(&(T::one() / T::from(i as usize)))) }
        } else {
            Vec::new()
        };
        // Each block holds its reciprocals or forcing terms until its coefficients are ready.
        let short = self.taps.last().unwrap().0 < 16;
        let mut values = if DIVIDE || (INTEGRATE && short) {
            std::mem::take(&mut reciprocals)
        } else {
            vec![0; len.next_multiple_of(16)]
        };
        if short {
            self.short_recurrence(&mut values, initial, ring);
        } else {
            values[0] = initial.clone().into() as u32;
            if INTEGRATE {
                for (d, seed) in self.forcing() {
                    values[d] = seed.into() as u32;
                }
            }
            let taps: Vec<_> = self
                .taps
                .iter()
                .map(|(d, constant, slope)| (*d, mont(constant), mont(slope)))
                .collect();
            unsafe {
                long_avx2::<DIVIDE, LINEAR>(&mut values, &taps, ring);
            }
            if INTEGRATE {
                unsafe { integrate_avx2(&mut values, &reciprocals, ring) };
            }
        }
        values.truncate(len);
        values.into_iter().map(|v| T::from(v as usize)).collect()
    }

    fn short_recurrence(&self, values: &mut [u32], initial: &T, ring: Montgomery) {
        const B: usize = 16;
        let zero = || -> [T; B] { std::array::from_fn(|_| T::zero()) };
        let mut intercepts = zero();
        let mut slopes = zero();
        for (d, constant, slope) in &self.taps {
            intercepts[*d] = constant.clone();
            slopes[*d] = slope.clone();
        }
        let small_inv = if DIVIDE {
            Self::reciprocals(B)
        } else {
            Vec::new()
        };
        let mut kernel = zero();
        kernel[0] = T::one();
        for i in 1..B {
            for d in 1..=i {
                let weight = intercepts[d].clone() + T::from(i) * &slopes[d];
                let prev = kernel[i - d].clone();
                kernel[i] += weight * prev;
            }
            if DIVIDE {
                kernel[i] *= &small_inv[i];
            }
        }
        let width = self.taps.last().unwrap().0;
        let mut left = vec![zero(); width];
        let mut right = if LINEAR {
            vec![zero(); width]
        } else {
            Vec::new()
        };
        let mut inverse = zero();
        inverse[0] = T::one();
        if DIVIDE {
            let mut denominator = kernel.clone();
            if LINEAR {
                for (d, _, slope) in &self.taps {
                    for i in *d..B {
                        denominator[i] -= kernel[i - d].clone() * slope;
                    }
                }
            }
            for i in 1..B {
                for j in 1..=i {
                    let prev = inverse[i - j].clone();
                    inverse[i] -= denominator[j].clone() * prev;
                }
            }
        } else {
            inverse = kernel.clone();
        }
        for j in 0..width {
            for t in 0..width - j {
                let d = j + 1 + t;
                let weight = intercepts[d].clone() + T::from(t) * &slopes[d];
                for i in t..B {
                    left[j][i] += inverse[i - t].clone() * &weight;
                    if LINEAR {
                        right[j][i] += inverse[i - t].clone() * &slopes[d];
                    }
                }
            }
        }
        // Splitting n/(n+t) = 1 - t/(n+t) separates the direct and integrated slope terms.
        if LINEAR {
            for (col, direct) in left.iter_mut().zip(&mut right) {
                for i in 0..B {
                    col[i] -= T::from(i) * &direct[i];
                }
                for i in (0..B).rev() {
                    for j in 1..=i {
                        let prev = direct[i - j].clone();
                        direct[i] += kernel[j].clone() * prev;
                    }
                }
            }
        }
        let mut columns_kernel = if DIVIDE { vec![zero(); B] } else { Vec::new() };
        for (j, col) in columns_kernel.iter_mut().enumerate() {
            col[j..].clone_from_slice(&kernel[..B - j]);
        }
        let mut f = zero();
        if INTEGRATE {
            for (d, seed) in self.forcing() {
                for i in d..B {
                    f[i] += seed.clone() * &kernel[i - d];
                }
            }
        } else {
            for (x, k) in f.iter_mut().zip(&kernel) {
                *x = initial.clone() * k;
            }
        }
        let columns = |matrix: &[[T; B]]| -> Vec<[u32; B]> {
            matrix
                .iter()
                .map(|col| std::array::from_fn(|i| ring.encode(col[i].clone().into())))
                .collect()
        };
        let matrices = [columns(&left), columns(&right), columns(&columns_kernel)];
        let first = f.map(|x| x.into() as u32);
        macro_rules! blocks {
            ($width:literal) => {
                unsafe {
                    short_avx2::<$width, DIVIDE, INTEGRATE, LINEAR>(values, &first, &matrices, ring)
                }
            };
        }
        match width {
            1..=2 => blocks!(2),
            3..=4 => blocks!(4),
            5..=6 => blocks!(6),
            7..=8 => blocks!(8),
            9..=10 => blocks!(10),
            _ => blocks!(16),
        }
    }
}

#[derive(Clone, Copy)]
struct Montgomery {
    modulus: u32,
    neg_inverse: u32,
}

impl Montgomery {
    fn encode(self, residue: usize) -> u32 {
        (((residue as u64) << 32) % u64::from(self.modulus)) as u32
    }

    fn multiply(self, a: u32, b: u32) -> u32 {
        self.reduce_sum(u64::from(a) * u64::from(b), false)
    }

    fn reduce_sum(self, mut sum: u64, wide: bool) -> u32 {
        if wide {
            let twice = u64::from(self.modulus) << 33;
            sum = sum.min(sum.wrapping_sub(twice));
        }
        let correction = (sum as u32).wrapping_mul(self.neg_inverse);
        let high = ((sum + u64::from(correction) * u64::from(self.modulus)) >> 32) as u32;
        let high = if wide {
            high.min(high.wrapping_sub(2 * self.modulus))
        } else {
            high
        };
        high.min(high.wrapping_sub(self.modulus))
    }

    #[target_feature(enable = "avx2")]
    fn multiply_packed(self, a: __m256i, b: __m256i) -> __m256i {
        let m = _mm256_set1_epi32(self.modulus as i32);
        let r = _mm256_set1_epi32(self.neg_inverse as i32);
        unsafe { montgomery_simd::montgomery_mul_256_canon(a, b, r, m) }
    }
}

#[target_feature(enable = "avx2")]
unsafe fn batch_reciprocals(len: usize, ring: Montgomery, invert: impl Fn(u32) -> u32) -> Vec<u32> {
    let mut inv = vec![0u32; len.next_multiple_of(16)];
    let modulus = ring.modulus;
    let advance = _mm256_set1_epi32(32);
    let (batches, tail) = inv[1..len].as_chunks_mut::<32>();
    unsafe {
        let mul = |a, b| ring.multiply_packed(a, b);
        for (b, rows) in batches.chunks_mut(128).enumerate() {
            let first = 1 + b * 4096;
            let mut prod = [_mm256_set1_epi32(1); 4];
            let mut x: [__m256i; 4] = std::array::from_fn(|i| {
                _mm256_add_epi32(
                    _mm256_set1_epi32((first + 8 * i) as i32),
                    _mm256_setr_epi32(0, 1, 2, 3, 4, 5, 6, 7),
                )
            });
            for row in &mut *rows {
                for j in 0..4 {
                    _mm256_storeu_si256(row.as_mut_ptr().add(8 * j).cast(), prod[j]);
                    prod[j] = mul(prod[j], x[j]);
                    x[j] = _mm256_add_epi32(x[j], advance);
                }
            }
            let mut totals = [0u32; 32];
            for (j, z) in prod.iter().enumerate() {
                _mm256_storeu_si256(totals.as_mut_ptr().add(8 * j).cast(), *z);
            }
            let mut inverse = [0u32; 32];
            let mut p = 1;
            let scale = |a: u32, b: u32| (u64::from(a) * u64::from(b) % u64::from(modulus)) as u32;
            for (slot, &v) in inverse.iter_mut().zip(&totals) {
                *slot = p;
                p = scale(p, v);
            }
            p = invert(p);
            for (slot, &v) in inverse.iter_mut().zip(&totals).rev() {
                *slot = scale(*slot, p);
                p = scale(p, v);
            }
            let mut back: [__m256i; 4] =
                std::array::from_fn(|j| _mm256_loadu_si256(inverse.as_ptr().add(8 * j).cast()));
            for row in rows.iter_mut().rev() {
                for j in 0..4 {
                    x[j] = _mm256_sub_epi32(x[j], advance);
                    let p = row.as_mut_ptr().add(8 * j).cast();
                    _mm256_storeu_si256(p, mul(_mm256_loadu_si256(p), back[j]));
                    back[j] = mul(back[j], x[j]);
                }
            }
        }
    }
    for (i, x) in tail.iter_mut().enumerate() {
        *x = invert((1 + batches.len() * 32 + i) as u32);
    }
    inv
}

#[target_feature(enable = "avx2")]
unsafe fn short_avx2<
    const WIDTH: usize,
    const DIVIDE: bool,
    const INTEGRATE: bool,
    const LINEAR: bool,
>(
    values: &mut [u32],
    first: &[u32; 16],
    matrices: &[Vec<[u32; 16]>; 3],
    ring: Montgomery,
) {
    let [forcing, direct, kernel] = matrices;
    let modulus = _mm256_set1_epi64x(i64::from(ring.modulus));
    let negative_inverse = _mm256_set1_epi64x(i64::from(ring.neg_inverse));
    unsafe {
        let mut numerator_columns = [_mm256_setzero_si256(); 64];
        let mut direct_columns = numerator_columns;
        let mut kernel_columns = numerator_columns;
        for (dst, matrix) in [
            (&mut numerator_columns, forcing),
            (&mut direct_columns, direct),
            (&mut kernel_columns, kernel),
        ] {
            for (out, column) in dst.as_chunks_mut::<4>().0.iter_mut().zip(matrix) {
                *out = load_block(column.as_ptr());
            }
        }
        let twice = _mm256_add_epi32(modulus, modulus);
        let below_twice = |v| _mm256_min_epu32(v, _mm256_sub_epi32(v, twice));
        macro_rules! product {
            ($matrix:ident, $source:ident, $width:expr, $reverse:literal) => {
                product!($matrix, $source, $width, $reverse;
                    0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15)
            };
            ($matrix:ident, $source:ident, $width:expr, $reverse:literal; $($j:literal),+) => {{
                let mut sums = [_mm256_setzero_si256(); 4];
                $(
                    if $j < $width {
                        let i = if $reverse { 15 - $j } else { $j };
                        let group = $source[i / 4];
                        let value = match i % 4 {
                            0 => _mm256_permute4x64_epi64::<0x00>(group),
                            1 => _mm256_permute4x64_epi64::<0x55>(group),
                            2 => _mm256_permute4x64_epi64::<0xaa>(group),
                            _ => _mm256_permute4x64_epi64::<0xff>(group),
                        };
                        let first = if $reverse { 0 } else { $j / 4 };
                        for k in first..4 {
                            sums[k] = _mm256_add_epi64(
                                sums[k],
                                _mm256_mul_epu32($matrix[$j * 4 + k], value),
                            );
                        }
                    }
                )+

                std::array::from_fn(|k| {
                    let wide = $width > 12 && ($reverse || k == 3);
                    reduce_sum(sums[k], modulus, negative_inverse, wide)
                })
            }};
        }
        let store = |out: &mut [u32; 16], current: &[__m256i; 4]| {
            for (side, pair) in current.as_chunks::<2>().0.iter().enumerate() {
                let dst = out.as_mut_ptr().add(side * 8).cast();
                let mut packed = pack_u32(pair[0], pair[1]);
                if INTEGRATE {
                    packed = ring.multiply_packed(packed, _mm256_loadu_si256(dst));
                }
                _mm256_storeu_si256(dst, packed);
            }
        };
        let mut previous = load_block(first.as_ptr());
        let (head, blocks) = values.as_chunks_mut::<16>().0.split_first_mut().unwrap();
        store(head, &previous);
        for out in blocks {
            let mut current = product!(numerator_columns, previous, WIDTH, true);
            if DIVIDE {
                let inverses = load_block(out.as_ptr());
                for k in 0..4 {
                    let x = reduce_sum(
                        _mm256_mul_epu32(current[k], inverses[k]),
                        modulus,
                        negative_inverse,
                        false,
                    );
                    current[k] = _mm256_min_epu32(x, _mm256_sub_epi32(x, modulus));
                }
                current = product!(kernel_columns, current, 16, false);
                if LINEAR {
                    let extra: [__m256i; 4] = product!(direct_columns, previous, WIDTH, true);
                    for k in 0..4 {
                        let x = if k == 0 {
                            current[k]
                        } else {
                            below_twice(current[k])
                        };
                        let y = if WIDTH <= 4 {
                            extra[k]
                        } else {
                            below_twice(extra[k])
                        };
                        current[k] = _mm256_add_epi32(x, y);
                    }
                }
            }
            for (k, value) in current.iter_mut().enumerate() {
                let products = if DIVIDE { 4 * (k + 1) } else { WIDTH };
                if LINEAR || products > 4 {
                    *value = below_twice(*value);
                }
                *value = _mm256_min_epu32(*value, _mm256_sub_epi32(*value, modulus));
            }
            store(out, &current);
            previous = current;
        }
    }
}

#[target_feature(enable = "avx2")]
unsafe fn long_avx2<const DIVIDE: bool, const LINEAR: bool>(
    values: &mut [u32],
    taps: &[(usize, u32, u32)],
    ring: Montgomery,
) {
    const B: usize = 16;
    let (near, far) = taps.split_at(taps.partition_point(|t| t.0 < B));
    let wide = far.len() > 12;
    let modulus = _mm256_set1_epi64x(i64::from(ring.modulus));
    let pinv = _mm256_set1_epi64x(i64::from(ring.neg_inverse));
    let far_columns: Vec<_> = far
        .iter()
        .map(|&(d, p, q)| {
            (
                d,
                _mm256_set1_epi64x(i64::from(p)),
                _mm256_set1_epi64x(i64::from(q)),
            )
        })
        .collect();
    let lag = near.first().map_or(1, |t| t.0);
    let lanes = _mm256_setr_epi32(0, 1, 2, 3, 4, 5, 6, 7);
    let indices: [i32; 8] = std::array::from_fn(|i| (i % lag) as i32);
    let history_indices = unsafe { _mm256_loadu_si256(indices.as_ptr().cast()) };
    let mut powers = [0; 8];
    if near.len() == 1 && !DIVIDE {
        let mut power = ring.encode(1);
        for dst in &mut powers {
            power = ring.multiply(power, near[0].1);
            *dst = power;
        }
    }
    let shifts = [1, 2, 4].map(|distance| {
        let step = lag * distance;
        let indices = _mm256_sub_epi32(lanes, _mm256_set1_epi32(step as i32));
        let active = _mm256_cmpgt_epi32(indices, _mm256_set1_epi32(-1));
        (
            step,
            indices,
            active,
            _mm256_set1_epi32(powers[distance - 1] as i32),
        )
    });
    let history: [u32; 8] = std::array::from_fn(|i| powers[i / lag]);
    let history_factor = unsafe { _mm256_loadu_si256(history.as_ptr().cast()) };
    let first_block = if near.is_empty() {
        if DIVIDE {
            values[1..B].fill(0);
        }
        B
    } else {
        0
    };
    let mut cut = 0;
    let last_tap = taps.last().unwrap().0;
    // Far loads end before the current padded block; partial histories are zero-extended.
    unsafe {
        for start in (first_block..values.len()).step_by(B) {
            let mut numerator = [_mm256_setzero_si256(); 4];
            let mut linear = numerator;
            while cut < far_columns.len() && far_columns[cut].0 <= start {
                cut += 1;
            }
            let accumulate = |weights: &mut [__m256i; 4], data: [__m256i; 4], c| {
                for k in 0..4 {
                    weights[k] = _mm256_add_epi64(weights[k], _mm256_mul_epu32(data[k], c));
                }
            };
            for &(d, p, q) in &far_columns[..cut] {
                let data = load_block(values.as_ptr().add(start - d));
                accumulate(&mut numerator, data, p);
                if LINEAR {
                    accumulate(&mut linear, data, q);
                }
            }
            for &(d, p, q) in &far_columns[cut..] {
                if d >= start + B {
                    break;
                }
                let mut tail = [0; B];
                tail[d - start..].copy_from_slice(&values[..start + B - d]);
                let data = load_block(tail.as_ptr());
                accumulate(&mut numerator, data, p);
                if LINEAR {
                    accumulate(&mut linear, data, q);
                }
            }
            if near.is_empty() || (near.len() == 1 && start >= B) {
                let m = _mm256_set1_epi32(ring.modulus as i32);
                let mul = |a, b| ring.multiply_packed(a, b);
                let add = |a, b| montgomery_simd::add_mod_256(a, b, m);
                for side in 0..2 {
                    let pos = start + 8 * side;
                    let reduce = |sums: &[__m256i; 4]| {
                        let lo = reduce_sum(sums[2 * side], modulus, pinv, wide);
                        let hi = reduce_sum(sums[2 * side + 1], modulus, pinv, wide);
                        canonicalize(pack_u32(lo, hi), m)
                    };
                    let slot = values.as_mut_ptr().add(pos).cast();
                    let input = _mm256_loadu_si256(slot);
                    let mut bias = reduce(&numerator);
                    if DIVIDE {
                        bias = mul(bias, input);
                    } else if start <= last_tap {
                        bias = add(bias, input);
                    }
                    if LINEAR {
                        bias = add(bias, reduce(&linear));
                    }
                    if let &[(lag, p, q)] = near {
                        let mut factor = _mm256_set1_epi32(p as i32);
                        if DIVIDE {
                            factor = mul(factor, input);
                        }
                        if LINEAR {
                            factor = add(factor, _mm256_set1_epi32(q as i32));
                        }
                        for &(step, shift, active, constant) in &shifts {
                            if step >= 8 {
                                break;
                            }
                            let previous =
                                _mm256_and_si256(active, _mm256_permutevar8x32_epi32(bias, shift));
                            bias = add(bias, mul(if DIVIDE { factor } else { constant }, previous));
                            if DIVIDE {
                                factor = _mm256_blendv_epi8(
                                    factor,
                                    mul(factor, _mm256_permutevar8x32_epi32(factor, shift)),
                                    active,
                                );
                            }
                        }
                        if !DIVIDE {
                            factor = history_factor;
                        }
                        let x = _mm256_loadu_si256(values.as_ptr().add(pos - lag).cast());
                        let history = if lag < 8 {
                            _mm256_permutevar8x32_epi32(x, history_indices)
                        } else {
                            x
                        };
                        bias = add(bias, mul(factor, history));
                    }
                    _mm256_storeu_si256(slot, bias);
                }
            } else {
                let mut constant_sums = [0u64; B];
                let mut slope_sums = [0u64; B];
                for k in 0..4 {
                    _mm256_storeu_si256(constant_sums.as_mut_ptr().add(4 * k).cast(), numerator[k]);
                    if LINEAR {
                        _mm256_storeu_si256(slope_sums.as_mut_ptr().add(4 * k).cast(), linear[k]);
                    }
                }
                for k in 0..B {
                    let i = start + k;
                    if i == 0 {
                        continue;
                    }
                    let mut constant = constant_sums[k];
                    let mut slope = slope_sums[k];
                    for &(d, p, q) in near {
                        if d > i {
                            break;
                        }
                        let v = u64::from(values[i - d]);
                        constant += v * u64::from(p);
                        if LINEAR {
                            slope += v * u64::from(q);
                        }
                    }
                    let mut v = ring.reduce_sum(constant, true);
                    if DIVIDE {
                        v = ring.multiply(v, values[i]);
                    } else {
                        v += values[i];
                        v = v.min(v.wrapping_sub(ring.modulus));
                    }
                    if LINEAR {
                        v += ring.reduce_sum(slope, true);
                        v = v.min(v.wrapping_sub(ring.modulus));
                    }
                    values[i] = v;
                }
            }
        }
    }
}

#[target_feature(enable = "avx2")]
unsafe fn integrate_avx2(values: &mut [u32], reciprocals: &[u32], ring: Montgomery) {
    for (x, y) in values
        .as_chunks_mut::<8>()
        .0
        .iter_mut()
        .zip(reciprocals.as_chunks::<8>().0)
    {
        unsafe {
            let value = _mm256_loadu_si256(x.as_ptr().cast());
            let scale = _mm256_loadu_si256(y.as_ptr().cast());
            let coefficient = ring.multiply_packed(value, scale);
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
fn canonicalize(v: __m256i, modulus: __m256i) -> __m256i {
    let twice = _mm256_add_epi32(modulus, modulus);
    let v = _mm256_min_epu32(v, _mm256_sub_epi32(v, twice));
    _mm256_min_epu32(v, _mm256_sub_epi32(v, modulus))
}
