use super::{
    FormalPowerSeriesCoefficient, MIntConvert, Recurrence, SimdBackend, montgomery_simd,
    simd_backend,
};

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
        let wide = len >= 8192 && simd_backend() == SimdBackend::Avx512;
        let mut reciprocals = if DIVIDE || INTEGRATE {
            let invert = |i: u32| mont(&(T::one() / T::from(i as usize)));
            unsafe {
                if wide {
                    avx512::batch_reciprocals(len, ring, invert)
                } else {
                    avx2::batch_reciprocals(len, ring, invert)
                }
            }
        } else {
            Vec::new()
        };
        let near = self.taps.partition_point(|t| t.0 < 16);
        let short = near == self.taps.len();
        // Each block holds its reciprocals or forcing terms until its coefficients are ready.
        let mut values = if DIVIDE || (INTEGRATE && short) {
            std::mem::take(&mut reciprocals)
        } else {
            vec![0; len.next_multiple_of(16)]
        };
        if INTEGRATE && !short {
            for (d, seed) in self.forcing() {
                values[d] = seed.into() as u32;
            }
        }
        let matrix_lag = match (wide, DIVIDE) {
            (false, false) => 2,
            (true, true) => 0,
            _ => 1,
        };
        let matrix = short || near > 1 || (near == 1 && self.taps[0].0 <= matrix_lag);
        let start = if matrix { near } else { 0 };
        let taps: Vec<_> = self.taps[start..]
            .iter()
            .map(|(d, constant, slope)| (*d, mont(constant), mont(slope)))
            .collect();
        if matrix {
            self.matrix_recurrence(&mut values, initial, ring, near, &taps, wide);
        } else {
            values[0] = initial.clone().into() as u32;
            let (near, far) = taps.split_at(near);
            let tap = near.first().copied();
            if let Some((lag, p, q)) = tap {
                if DIVIDE {
                    values[1..lag].fill(0);
                }
                for i in lag..16 {
                    let prev = values[i - lag];
                    let mut v = ring.multiply(p, prev);
                    if DIVIDE {
                        v = ring.multiply(v, values[i]);
                        if LINEAR {
                            v = ring.add(v, ring.multiply(q, prev));
                        }
                    } else {
                        v = ring.add(v, values[i]);
                    }
                    values[i] = v;
                }
            } else if DIVIDE {
                values[1..16].fill(0);
            }
            let scan_limit = if DIVIDE { 4 } else { 8 };
            unsafe {
                if wide && (LINEAR || tap.is_none_or(|(lag, _, _)| lag < scan_limit)) {
                    avx512::long::<DIVIDE, INTEGRATE, LINEAR>(&mut values, tap, far, ring);
                } else {
                    avx2::long::<DIVIDE, INTEGRATE, LINEAR>(&mut values, tap, far, ring);
                }
            }
        }
        if INTEGRATE && !short {
            unsafe { avx2::integrate(&mut values, &reciprocals, ring) };
        }
        values.truncate(len);
        values.into_iter().map(|v| T::from(v as usize)).collect()
    }

    fn matrix_recurrence(
        &self,
        values: &mut [u32],
        initial: &T,
        ring: Montgomery,
        near: usize,
        far: &[(usize, u32, u32)],
        wide: bool,
    ) {
        const B: usize = 16;
        let zero = || -> [T; B] { std::array::from_fn(|_| T::zero()) };
        let mut intercepts = zero();
        let mut slopes = zero();
        for (d, constant, slope) in &self.taps[..near] {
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
        let width = self.taps[near - 1].0;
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
                for (d, _, slope) in &self.taps[..near] {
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
        let triangular = |coefficients: &[T; B]| -> Vec<[u32; B]> {
            let encoded: [u32; B] =
                std::array::from_fn(|i| ring.encode(coefficients[i].clone().into()));
            (0..B)
                .map(|j| {
                    let mut col = [0; B];
                    col[j..].copy_from_slice(&encoded[..B - j]);
                    col
                })
                .collect()
        };
        // With division, the external numerator passes through inverse, degree division, then kernel.
        let matrices = [
            columns(&left),
            columns(&right),
            if DIVIDE {
                triangular(&kernel)
            } else {
                Vec::new()
            },
            if far.is_empty() {
                Vec::new()
            } else {
                triangular(&inverse)
            },
        ];
        let first = f.map(|x| x.into() as u32);
        macro_rules! solve {
            ($backend:ident, $width:literal) => {
                if far.is_empty() {
                    $backend::matrix::<$width, DIVIDE, INTEGRATE, LINEAR, false>(
                        values, &first, &matrices, far, ring,
                    )
                } else {
                    $backend::matrix::<$width, DIVIDE, INTEGRATE, LINEAR, true>(
                        values, &first, &matrices, far, ring,
                    )
                }
            };
        }
        macro_rules! blocks {
            ($width:literal) => {
                unsafe {
                    if wide {
                        solve!(avx512, $width)
                    } else {
                        solve!(avx2, $width)
                    }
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

    fn add(self, a: u32, b: u32) -> u32 {
        let v = a + b;
        v.min(v.wrapping_sub(self.modulus))
    }

    fn multiply(self, a: u32, b: u32) -> u32 {
        let product = u64::from(a) * u64::from(b);
        let correction = (product as u32).wrapping_mul(self.neg_inverse);
        let high = ((product + u64::from(correction) * u64::from(self.modulus)) >> 32) as u32;
        high.min(high.wrapping_sub(self.modulus))
    }
}

macro_rules! unroll_columns {
    ($column:ident; $($i:literal),+) => { $($column($i);)+ };
}

macro_rules! recurrence_kernels {
    ($feature:literal) => {
        const PACKED_LANES: usize = std::mem::size_of::<Vector>() / std::mem::size_of::<u32>();
        const LANES: usize = PACKED_LANES / 2;
        const GROUPS: usize = 16 / LANES;

        #[target_feature(enable = $feature)]
        pub unsafe fn batch_reciprocals(
            len: usize,
            ring: Montgomery,
            invert: impl Fn(u32) -> u32,
        ) -> Vec<u32> {
            const ROW: usize = 4 * PACKED_LANES;
            let mut inv = vec![0u32; len.next_multiple_of(16)];
            let modulus = ring.modulus;
            let advance = splat32(ROW as i32);
            let start = len - (len / 2).next_multiple_of(ROW);
            let (batches, _) = inv[start..len].as_chunks_mut::<ROW>();
            unsafe {
                for (b, rows) in batches.chunks_mut(1024).enumerate() {
                    let first = start + b * 1024 * ROW;
                    let mut prod = [splat32(1); 4];
                    let mut x: [Vector; 4] = std::array::from_fn(|i| {
                        add32(splat32((first + PACKED_LANES * i) as i32), lane_indices())
                    });
                    for row in &mut *rows {
                        for j in 0..4 {
                            store(row.as_mut_ptr().add(PACKED_LANES * j).cast(), prod[j]);
                            prod[j] = multiply(ring, prod[j], x[j]);
                            x[j] = add32(x[j], advance);
                        }
                    }
                    let mut totals = [0u32; ROW];
                    for (j, z) in prod.iter().enumerate() {
                        store(totals.as_mut_ptr().add(PACKED_LANES * j).cast(), *z);
                    }
                    let mut inverse = [0u32; ROW];
                    let mut p = ring.encode(1);
                    for (slot, &v) in inverse.iter_mut().zip(&totals) {
                        *slot = p;
                        p = ring.multiply(p, v);
                    }
                    p = invert(p);
                    for (slot, &v) in inverse.iter_mut().zip(&totals).rev() {
                        *slot = ring.multiply(*slot, p);
                        p = ring.multiply(p, v);
                    }
                    let mut back: [Vector; 4] = std::array::from_fn(|j| {
                        load(inverse.as_ptr().add(PACKED_LANES * j).cast())
                    });
                    for row in rows.iter_mut().rev() {
                        for j in 0..4 {
                            x[j] = sub32(x[j], advance);
                            let p = row.as_mut_ptr().add(PACKED_LANES * j).cast();
                            store(p, multiply(ring, load(p), back[j]));
                            back[j] = multiply(ring, back[j], x[j]);
                        }
                    }
                }
            }
            // In the lower half, (i^-1) = 2 * (2i)^-1, including in Montgomery representation.
            let mut i = start;
            while i >= 2 * PACKED_LANES {
                i -= PACKED_LANES;
                unsafe {
                    let p = inv.as_ptr().add(2 * i);
                    let pair = pack_u32(load(p.cast()), load(p.add(PACKED_LANES).cast()));
                    let twice = add_mod(pair, pair, splat32(modulus as i32));
                    store(inv.as_mut_ptr().add(i).cast(), twice);
                }
            }
            for i in (1..i).rev() {
                let twice = inv[2 * i] * 2;
                inv[i] = twice.min(twice.wrapping_sub(modulus));
            }
            inv
        }

        #[target_feature(enable = $feature)]
        pub unsafe fn matrix<
            const WIDTH: usize,
            const DIVIDE: bool,
            const INTEGRATE: bool,
            const LINEAR: bool,
            const FAR: bool,
        >(
            values: &mut [u32],
            first: &[u32; 16],
            matrices: &[Vec<[u32; 16]>; 4],
            far: &[(usize, u32, u32)],
            ring: Montgomery,
        ) {
            let [forcing, direct, kernel, external] = matrices;
            let far = pack_taps(far);
            let mut active = 0;
            let modulus = splat64(i64::from(ring.modulus));
            let negative_inverse = splat64(i64::from(ring.neg_inverse));
            unsafe {
                let mut numerator_columns = [zero(); 16 * GROUPS];
                let mut direct_columns = numerator_columns;
                let mut kernel_columns = numerator_columns;
                let mut external_columns = numerator_columns;
                for (dst, matrix) in [
                    (&mut numerator_columns, forcing),
                    (&mut direct_columns, direct),
                    (&mut kernel_columns, kernel),
                    (&mut external_columns, external),
                ] {
                    for (out, column) in dst.as_chunks_mut::<GROUPS>().0.iter_mut().zip(matrix) {
                        *out = load_block(column.as_ptr());
                    }
                }
                let twice = add32(modulus, modulus);
                let below_twice = |v| min32(v, sub32(v, twice));
                let mut previous = load_block(first.as_ptr());
                store_block::<INTEGRATE>(values.as_mut_ptr(), &previous, ring, !FAR);
                let degrees: [u32; 16] = std::array::from_fn(|i| ring.encode(16 + i));
                let mut degree = load_block(degrees.as_ptr());
                let step = splat64(i64::from(ring.encode(16)));
                for start in (16..values.len()).step_by(16) {
                    let (history, out) = values.split_at_mut(start);
                    let mut current = product::<WIDTH, true>(
                        &numerator_columns,
                        &previous,
                        modulus,
                        negative_inverse,
                    );
                    if FAR {
                        let sums = far_sums::<LINEAR, false>(history, &far, &mut active);
                        let bias = external_bias::<INTEGRATE, LINEAR>(
                            sums,
                            &degree,
                            out,
                            far.len() > 12,
                            ring,
                        );
                        if LINEAR {
                            for v in &mut degree {
                                *v = add_mod(*v, step, modulus);
                            }
                        }
                        let extra = product::<16, false>(
                            &external_columns,
                            &bias,
                            modulus,
                            negative_inverse,
                        );
                        for k in 0..GROUPS {
                            current[k] = add_mod(
                                canonicalize(current[k], modulus),
                                canonicalize(extra[k], modulus),
                                modulus,
                            );
                        }
                    }
                    if DIVIDE {
                        let inverses = load_block(out.as_ptr());
                        for k in 0..GROUPS {
                            let x = reduce_sum(
                                mul32(current[k], inverses[k]),
                                modulus,
                                negative_inverse,
                                false,
                            );
                            current[k] = min32(x, sub32(x, modulus));
                        }
                        current = product::<16, false>(
                            &kernel_columns,
                            &current,
                            modulus,
                            negative_inverse,
                        );
                        if LINEAR {
                            let extra = product::<WIDTH, true>(
                                &direct_columns,
                                &previous,
                                modulus,
                                negative_inverse,
                            );
                            for k in 0..GROUPS {
                                let x = if LANES == 4 && k == 0 {
                                    current[k]
                                } else {
                                    below_twice(current[k])
                                };
                                let y = if WIDTH <= 4 {
                                    extra[k]
                                } else {
                                    below_twice(extra[k])
                                };
                                current[k] = add32(x, y);
                            }
                        }
                    }
                    for (k, value) in current.iter_mut().enumerate() {
                        let products = if DIVIDE { LANES * (k + 1) } else { WIDTH };
                        if LINEAR || products > 4 {
                            *value = below_twice(*value);
                        }
                        *value = min32(*value, sub32(*value, modulus));
                    }
                    store_block::<INTEGRATE>(out.as_mut_ptr(), &current, ring, !FAR);
                    previous = current;
                }
            }
        }

        #[target_feature(enable = $feature)]
        pub unsafe fn long<const DIVIDE: bool, const INTEGRATE: bool, const LINEAR: bool>(
            values: &mut [u32],
            near: Option<(usize, u32, u32)>,
            far: &[(usize, u32, u32)],
            ring: Montgomery,
        ) {
            unsafe {
                match near {
                    Some(tap) if DIVIDE || tap.0 < PACKED_LANES => {
                        direct::<DIVIDE, INTEGRATE, LINEAR, true, true>(values, tap, far, ring)
                    }
                    Some(tap) => {
                        direct::<DIVIDE, INTEGRATE, LINEAR, true, false>(values, tap, far, ring)
                    }
                    None => direct::<DIVIDE, INTEGRATE, LINEAR, false, false>(
                        values,
                        (PACKED_LANES, 0, 0),
                        far,
                        ring,
                    ),
                }
            }
        }

        #[target_feature(enable = $feature)]
        unsafe fn direct<
            const DIVIDE: bool,
            const INTEGRATE: bool,
            const LINEAR: bool,
            const SINGLE: bool,
            const SCAN: bool,
        >(
            values: &mut [u32],
            (lag, p, q): (usize, u32, u32),
            far: &[(usize, u32, u32)],
            ring: Montgomery,
        ) {
            let far = pack_taps(far);
            let mut powers = [p; PACKED_LANES];
            if !DIVIDE && SCAN {
                for i in 1..PACKED_LANES {
                    powers[i] = ring.multiply(powers[i - 1], p);
                }
            }
            let steps = DISTANCES.map(|distance| {
                let n = lag * distance;
                let (index, mask) = shift(n);
                (n, index, mask, splat32(powers[distance - 1] as i32))
            });
            let indices: [i32; PACKED_LANES] =
                std::array::from_fn(|i| (PACKED_LANES - lag.min(PACKED_LANES) + i % lag) as i32);
            let history_scale: [u32; PACKED_LANES] = std::array::from_fn(|i| powers[i / lag]);
            let modulus = splat32(ring.modulus as i32);
            let mut active = 0;
            unsafe {
                let indices = load(indices.as_ptr().cast());
                let history_scale = load(history_scale.as_ptr().cast());
                let mut previous = load(values.as_ptr().add(16 - PACKED_LANES).cast());
                for start in (16..values.len()).step_by(16) {
                    let [constant, slope] =
                        far_sums::<LINEAR, true>(&values[..start], &far, &mut active);
                    for side in 0..(16 / PACKED_LANES) {
                        let reduce = |sum: &[Vector; GROUPS]| {
                            let m = splat64(i64::from(ring.modulus));
                            let r = splat64(i64::from(ring.neg_inverse));
                            let wide = far.len() > 12;
                            let lo = reduce_sum(sum[side * 2], m, r, wide);
                            let hi = reduce_sum(sum[side * 2 + 1], m, r, wide);
                            canonicalize(pack_far(lo, hi), modulus)
                        };
                        let ptr = values.as_mut_ptr().add(start + side * PACKED_LANES);
                        let input = load(ptr.cast());
                        let mut bias = reduce(&constant);
                        if DIVIDE {
                            bias = multiply(ring, bias, input);
                        } else if INTEGRATE && start <= far.last().unwrap().0 {
                            bias = add_mod(bias, input, modulus);
                        }
                        if LINEAR {
                            bias = add_mod(bias, reduce(&slope), modulus);
                        }
                        if SINGLE {
                            let mut factor = splat32(p as i32);
                            if DIVIDE {
                                factor = multiply(ring, factor, input);
                            }
                            if LINEAR {
                                factor = add_mod(factor, splat32(q as i32), modulus);
                            }
                            if SCAN {
                                for &(n, index, mask, power) in &steps {
                                    if n >= PACKED_LANES {
                                        break;
                                    }
                                    let shifted = masked_permute(bias, index, mask);
                                    bias = add_mod(
                                        bias,
                                        multiply(
                                            ring,
                                            if DIVIDE { factor } else { power },
                                            shifted,
                                        ),
                                        modulus,
                                    );
                                    if DIVIDE {
                                        factor = blend(
                                            factor,
                                            multiply(ring, factor, permute(factor, index)),
                                            mask,
                                        );
                                    }
                                }
                            }
                            let past = if SCAN && lag < PACKED_LANES {
                                permute(previous, indices)
                            } else {
                                load(ptr.sub(lag).cast())
                            };
                            bias = add_mod(
                                bias,
                                multiply(
                                    ring,
                                    if DIVIDE || !SCAN {
                                        factor
                                    } else {
                                        history_scale
                                    },
                                    past,
                                ),
                                modulus,
                            );
                        }
                        store(ptr.cast(), bias);
                        previous = bias;
                    }
                }
            }
        }

        #[inline(always)]
        unsafe fn product<const WIDTH: usize, const REVERSE: bool>(
            matrix: &[Vector; 16 * GROUPS],
            source: &[Vector; GROUPS],
            modulus: Vector,
            inverse: Vector,
        ) -> [Vector; GROUPS] {
            unsafe {
                let mut sums = [zero(); GROUPS];
                let mut column = |j: usize| {
                    if j < WIDTH {
                        let i = if REVERSE { 15 - j } else { j };
                        let value = broadcast(source[i / LANES], i % LANES);
                        let first = if REVERSE { 0 } else { j / LANES };
                        for k in first..GROUPS {
                            sums[k] = add64(sums[k], mul32(matrix[j * GROUPS + k], value));
                        }
                    }
                };
                unroll_columns!(column; 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15);
                std::array::from_fn(|k| {
                    reduce_sum(
                        sums[k],
                        modulus,
                        inverse,
                        WIDTH > 12 && (REVERSE || k + 1 == GROUPS),
                    )
                })
            }
        }

        #[inline(always)]
        unsafe fn far_sums<const LINEAR: bool, const DIRECT: bool>(
            history: &[u32],
            far: &[(usize, Vector, Vector)],
            active: &mut usize,
        ) -> [[Vector; GROUPS]; 2] {
            unsafe {
                let mut constant = [zero(); GROUPS];
                let mut slope = constant;
                let start = history.len();
                while *active < far.len() && far[*active].0 <= start {
                    *active += 1;
                }
                let mut accumulate = |data: [Vector; GROUPS], p: Vector, q: Vector| {
                    for k in 0..GROUPS {
                        constant[k] = add64(constant[k], mul32(data[k], p));
                        if LINEAR {
                            slope[k] = add64(slope[k], mul32(data[k], q));
                        }
                    }
                };
                for &(d, p, q) in &far[..*active] {
                    let ptr = history.as_ptr().add(start - d);
                    let data = if DIRECT {
                        load_far(ptr)
                    } else {
                        load_block(ptr)
                    };
                    accumulate(data, p, q);
                }
                for &(d, p, q) in &far[*active..] {
                    if d >= start + 16 {
                        break;
                    }
                    let mut tail = [0; 16];
                    tail[d - start..].copy_from_slice(&history[..start + 16 - d]);
                    let data = if DIRECT {
                        load_far(tail.as_ptr())
                    } else {
                        load_block(tail.as_ptr())
                    };
                    accumulate(data, p, q);
                }
                [constant, slope]
            }
        }

        #[target_feature(enable = $feature)]
        unsafe fn external_bias<const INTEGRATE: bool, const LINEAR: bool>(
            [constant, slope]: [[Vector; GROUPS]; 2],
            degree: &[Vector; GROUPS],
            out: &[u32],
            wide: bool,
            ring: Montgomery,
        ) -> [Vector; GROUPS] {
            unsafe {
                let modulus = splat64(i64::from(ring.modulus));
                let inverse = splat64(i64::from(ring.neg_inverse));
                let seed = if INTEGRATE {
                    load_block(out.as_ptr())
                } else {
                    [zero(); GROUPS]
                };
                std::array::from_fn(|k| {
                    let reduce = |s| canonicalize(reduce_sum(s, modulus, inverse, wide), modulus);
                    let mut v = reduce(constant[k]);
                    if INTEGRATE {
                        v = add_mod(v, seed[k], modulus);
                    }
                    if LINEAR {
                        let u =
                            reduce_sum(mul32(reduce(slope[k]), degree[k]), modulus, inverse, false);
                        v = add_mod(v, min32(u, sub32(u, modulus)), modulus);
                    }
                    v
                })
            }
        }

        #[target_feature(enable = $feature)]
        fn pack_taps(taps: &[(usize, u32, u32)]) -> Vec<(usize, Vector, Vector)> {
            taps.iter()
                .map(|&(d, p, q)| (d, splat64(i64::from(p)), splat64(i64::from(q))))
                .collect()
        }

        #[target_feature(enable = $feature)]
        unsafe fn store_block<const INTEGRATE: bool>(
            dst: *mut u32,
            current: &[Vector; GROUPS],
            ring: Montgomery,
            short: bool,
        ) {
            for (i, pair) in current.as_chunks::<2>().0.iter().enumerate() {
                unsafe {
                    let ptr = dst.add(i * PACKED_LANES).cast();
                    let mut v = pack_u32(pair[0], pair[1]);
                    if INTEGRATE && short {
                        v = multiply(ring, v, load(ptr));
                    }
                    store(ptr, v);
                }
            }
        }

        #[target_feature(enable = $feature)]
        fn canonicalize(v: Vector, modulus: Vector) -> Vector {
            let twice = add32(modulus, modulus);
            let v = min32(v, sub32(v, twice));
            min32(v, sub32(v, modulus))
        }

        #[target_feature(enable = $feature)]
        fn multiply(ring: Montgomery, a: Vector, b: Vector) -> Vector {
            unsafe {
                montgomery_mul(
                    a,
                    b,
                    splat32(ring.neg_inverse as i32),
                    splat32(ring.modulus as i32),
                )
            }
        }
    };
}

mod avx2;
mod avx512;
