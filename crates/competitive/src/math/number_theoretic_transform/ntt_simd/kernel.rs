use super::{MInt, MIntBase, Montgomery32NttModulus, SimdBackend, simd_backend};

pub const LAZY_THRESHOLD: u32 = 1 << 30;

#[inline]
pub fn add_scalar<M>(x: u32, y: u32) -> u32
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
pub fn sub_scalar<M>(x: u32, y: u32) -> u32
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
pub fn mul_scalar<M>(x: u32, y: u32) -> u32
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

#[inline]
pub fn normalize_scalar<M>(x: u32) -> u32
where
    M: Montgomery32NttModulus,
{
    if x >= M::MOD { x - M::MOD } else { x }
}

#[target_feature(enable = "avx2")]
pub fn finish_blocks<M, const INVERSE: bool, const NEGACYCLIC: bool>(values: &mut [MInt<M>])
where
    M: Montgomery32NttModulus,
{
    if simd_backend() == SimdBackend::Avx512 {
        unsafe {
            super::ntt_avx512::finish_blocks::<M, INVERSE, NEGACYCLIC>(values);
        }
    } else {
        super::ntt_avx2::finish_blocks::<M, INVERSE, NEGACYCLIC>(values);
    }
}

macro_rules! ntt_kernel {
    ($feature:literal, $lanes:literal, $groups:literal) => {
        #[inline]
        #[target_feature(enable = $feature)]
        fn transform_four<M, const INVERSE: bool>(mut x: Vector, twiddle: Vector) -> Vector
        where
            M: Montgomery32NttModulus,
        {
            let roots = if INVERSE {
                &M::INFO.inv_root
            } else {
                &M::INFO.root
            };
            let r = splat(M::R as i32);
            let modulus = splat(M::MOD as i32);
            let modulus2 = splat((M::MOD * 2) as i32);
            let one = M::N1 as i32;
            let root = roots[2] as i32;
            let imag = if INVERSE {
                _mm_setr_epi32(one, root, one, root)
            } else {
                _mm_setr_epi32(one, one, root, root)
            };
            let imag = expand_eight(_mm256_broadcastsi128_si256(imag));
            if !INVERSE {
                x = mul(x, twiddle, r, modulus);
            }
            let pair = if INVERSE {
                let y = shuffle::<0xb1>(x);
                let sum = add_mod(x, y, modulus2);
                let diff = sub_mod(x, y, modulus2);
                let sum = shuffle::<0x88>(sum);
                let diff = shuffle::<0x88>(diff);
                let diff = mul(diff, imag, r, modulus);
                unpack_low(sum, diff)
            } else {
                let y = shuffle::<0x4e>(x);
                let sum = add_mod(x, y, modulus2);
                let diff = sub_mod(x, y, modulus2);
                unpack_low(sum, diff)
            };
            let left = shuffle::<0xa0>(pair);
            let mut right = shuffle::<0xf5>(pair);
            if !INVERSE {
                right = mul(right, imag, r, modulus);
            }
            let sum = add_mod(left, right, modulus2);
            let diff = sub_mod(left, right, modulus2);
            let mut value = blend_odd(sum, diff);
            if INVERSE {
                value = shuffle::<0xd8>(value);
                value = mul(value, twiddle, r, modulus);
            }
            value
        }

        #[target_feature(enable = $feature)]
        pub fn finish_blocks<M, const INVERSE: bool, const NEGACYCLIC: bool>(values: &mut [MInt<M>])
        where
            M: Montgomery32NttModulus,
        {
            const GROUP_BITS: usize = ($groups as usize).trailing_zeros() as usize;
            let (start, rates) = &const {
                let (roots, opposite) = if INVERSE {
                    (M::INFO.inv_root, M::INFO.root)
                } else {
                    (M::INFO.root, M::INFO.inv_root)
                };
                let mut start = [[M::N1; 8]; $groups];
                let mut group = 0;
                while group < $groups {
                    let mut phase = M::N1;
                    let mut bit = 0;
                    while bit < GROUP_BITS {
                        if group & (1 << bit) != 0 {
                            phase = mod_mul(phase, roots[bit + 4], M::MOD, M::R);
                        }
                        bit += 1;
                    }
                    let mut j = 1;
                    while j < 8 {
                        start[group][j] = mod_mul(start[group][j - 1], phase, M::MOD, M::R);
                        j += 1;
                    }
                    group += 1;
                }
                let mut rates = [[M::N1; 8]; 32];
                let mut t = 0;
                // A carry past t bit-reversed groups advances all eight phases together.
                while t + GROUP_BITS + 4 <= M::RANK as usize {
                    let w = roots[t + GROUP_BITS + 4];
                    let cube = mod_mul(mod_mul(w, w, M::MOD, M::R), w, M::MOD, M::R);
                    let ratio = mod_mul(
                        start[$groups - 1][1],
                        mod_mul(cube, opposite[3], M::MOD, M::R),
                        M::MOD,
                        M::R,
                    );
                    let mut j = 1;
                    while j < 8 {
                        rates[t][j] = mod_mul(rates[t][j - 1], ratio, M::MOD, M::R);
                        j += 1;
                    }
                    t += 1;
                }
                (start, rates)
            };
            let r = splat(M::R as i32);
            let modulus = splat(M::MOD as i32);
            let modulus2 = splat((M::MOD * 2) as i32);
            let scale = splat(if INVERSE {
                M::mod_inv(<M as MIntConvert<u32>>::from(8))
            } else {
                M::N1
            } as i32);
            let twiddle = expand_eight(super::ntt_avx2::four_twiddle::<M, INVERSE>());
            let mut phases: [Vector; 8 * $groups / $lanes] = std::array::from_fn(|j| {
                // SAFETY: start holds exactly one full vector per phase.
                let phase = unsafe { load(start.as_ptr().cast::<Vector>().add(j)) };
                mul(scale, phase, r, modulus)
            });
            if NEGACYCLIC {
                // The block transform applies the twist to powers of x^8.
                let root = M::INFO.root[values.len().trailing_zeros() as usize + 1];
                let mut powers = [M::N1; 8];
                for j in 1..8 {
                    powers[j] = M::mod_mul(powers[j - 1], root);
                }
                // SAFETY: powers contains a full vector of eight residues.
                let offset = expand_eight(unsafe { _mm256_loadu_si256(powers.as_ptr().cast()) });
                for phase in &mut phases {
                    *phase = mul(*phase, offset, r, modulus);
                }
            }
            for (i, group) in values.chunks_exact_mut(8 * $groups).enumerate() {
                let rate = &rates[i.trailing_ones() as usize];
                // SAFETY: each rate contains eight u32 lanes.
                let rate = expand_eight(unsafe { _mm256_loadu_si256(rate.as_ptr().cast()) });
                for (phase, block) in phases.iter_mut().zip(group.as_chunks_mut::<$lanes>().0) {
                    // SAFETY: each block contains exactly one vector.
                    let mut x = unsafe { load(block.as_ptr().cast()) };
                    if !INVERSE {
                        x = butterfly_halves(mul(x, *phase, r, modulus), modulus2);
                    }
                    x = transform_four::<M, INVERSE>(x, twiddle);
                    if INVERSE {
                        x = mul(butterfly_halves(x, modulus2), *phase, r, modulus);
                    }
                    unsafe { store(block.as_mut_ptr().cast(), min(x, sub(x, modulus))) };
                    *phase = mul(*phase, rate, r, modulus);
                }
            }
        }

        #[target_feature(enable = $feature)]
        pub fn twist<M>(a: &mut [MInt<M>], level: usize)
        where
            M: Montgomery32NttModulus,
        {
            let roots = &M::INFO.root;
            let root = roots[level];
            let mut phases = [M::N1; $lanes];
            for i in 1..$lanes {
                phases[i] = M::mod_mul(phases[i - 1], root);
            }
            let step = roots[level - ($lanes as usize).trailing_zeros() as usize];
            let step2 = M::mod_mul(step, step);
            let stride = splat(M::mod_mul(step2, step2) as i32);
            let modulus = splat(M::MOD as i32);
            let inverse = splat(M::R as i32);
            // SAFETY: each array holds exactly one vector of 32-bit Montgomery residues.
            let phase = unsafe { load(phases.as_ptr().cast()) };
            let advance = |x, w: u32| mul_canon(x, splat(w as i32), inverse, modulus);
            let second = advance(phase, step);
            let mut phases = [phase, second, advance(phase, step2), advance(second, step2)];
            for group in a.as_chunks_mut::<$lanes>().0.chunks_mut(4) {
                for (row, phase) in group.iter_mut().zip(&mut phases) {
                    // SAFETY: each row contains one full vector.
                    unsafe {
                        let x = load(row.as_ptr().cast());
                        store(
                            row.as_mut_ptr().cast(),
                            mul_canon(x, *phase, inverse, modulus),
                        );
                    }
                    *phase = mul_canon(*phase, stride, inverse, modulus);
                }
            }
        }

        #[target_feature(enable = $feature)]
        fn normalize<M>(a: &mut [u32])
        where
            M: Montgomery32NttModulus,
        {
            let mod_vec = splat(M::MOD as i32);
            let mut i = 0;
            while i + $lanes <= a.len() {
                let x = unsafe { load(a.as_ptr().add(i).cast()) };
                let y = min(x, sub(x, mod_vec));
                unsafe { store(a.as_mut_ptr().add(i).cast(), y) };
                i += $lanes;
            }
            while i < a.len() {
                a[i] = normalize_scalar::<M>(a[i]);
                i += 1;
            }
        }

        #[inline]
        #[target_feature(enable = $feature)]
        fn multiply<M>(a: Vector, b: Vector, r_vec: Vector, mod_vec: Vector) -> Vector
        where
            M: Montgomery32NttModulus,
        {
            if M::MOD < LAZY_THRESHOLD {
                mul(a, b, r_vec, mod_vec)
            } else {
                mul_canon(a, b, r_vec, mod_vec)
            }
        }

        #[target_feature(enable = $feature)]
        pub unsafe fn pointwise_multiply<M>(f: &mut [MInt<M>], g: &[MInt<M>])
        where
            M: Montgomery32NttModulus,
        {
            let r_vec = splat(M::R as i32);
            let mod_vec = splat(M::MOD as i32);
            let mut i = 0;
            while i + $lanes <= f.len() {
                let a = unsafe { load(f.as_ptr().add(i).cast()) };
                let b = unsafe { load(g.as_ptr().add(i).cast()) };
                let x = mul_canon(a, b, r_vec, mod_vec);
                unsafe { store(f.as_mut_ptr().add(i).cast(), x) };
                i += $lanes;
            }
            while i < f.len() {
                f[i] *= g[i];
                i += 1;
            }
        }

        #[inline]
        #[target_feature(enable = $feature)]
        pub fn ntt_batch<M, const SINGLE: bool>(a: &mut [MInt<M>], width: usize)
        where
            M: Montgomery32NttModulus,
        {
            let width = if SINGLE { 1 } else { width };
            let n = a.len() / width;
            if n <= 1 {
                return;
            }
            let ptr = a.as_mut_ptr() as *mut u32;
            let a = unsafe { std::slice::from_raw_parts_mut(ptr, a.len()) };
            let mod_vec = splat(M::MOD as i32);
            let add_modulus = splat(if M::MOD < LAZY_THRESHOLD {
                M::MOD * 2
            } else {
                M::MOD
            } as i32);
            let r_vec = splat(M::R as i32);
            let imag = M::INFO.root[2];
            let imag_vec = splat(imag as i32);

            let mut v = n / 2;
            if n.trailing_zeros() & 1 == 1 {
                let half = v * width;
                let step = if $lanes == 8 && SINGLE && half == 4 {
                    4
                } else {
                    $lanes
                };
                let mut i = 0;
                while i + step <= half {
                    let [x0, x1] = unsafe {
                        [
                            load_step(a.as_ptr().add(i), step),
                            load_step(a.as_ptr().add(half + i), step),
                        ]
                    };
                    let y0 = add_mod(x0, x1, add_modulus);
                    let y1 = sub_mod(x0, x1, add_modulus);
                    unsafe {
                        store_step(a.as_mut_ptr().add(i), y0, step);
                        store_step(a.as_mut_ptr().add(half + i), y1, step);
                    }
                    i += step;
                }
                while i < half {
                    let x0 = a[i];
                    let x1 = a[half + i];
                    a[i] = add_scalar::<M>(x0, x1);
                    a[half + i] = sub_scalar::<M>(x0, x1);
                    i += 1;
                }
                v >>= 1;
            }
            while v > 1 {
                if width == 1 && v == 2 && a.len() >= 8 && M::MOD < LAZY_THRESHOLD {
                    super::ntt_avx2::ntt_four_avx2::<M, false>(a);
                    break;
                }
                let half = (v >> 1) * width;
                let step = if $lanes == 8 && SINGLE && half == 4 {
                    4
                } else {
                    $lanes
                };
                let mut w1 = M::N1;
                let mut w2 = w1;
                let mut w3 = w1;
                for (s, block) in a.chunks_exact_mut((v << 1) * width).enumerate() {
                    let base = block.as_mut_ptr();
                    let ll = base;
                    let [lr, rl, rr] = unsafe {
                        [
                            base.add(half),
                            base.add(v * width),
                            base.add(v * width + half),
                        ]
                    };

                    let w1v = splat(w1 as i32);
                    let w2v = splat(w2 as i32);
                    let w3v = splat(w3 as i32);

                    let mut i = 0;
                    while i + step <= half {
                        let [x0, x1, x2, x3] = unsafe {
                            [
                                load_step(ll.add(i), step),
                                load_step(lr.add(i), step),
                                load_step(rl.add(i), step),
                                load_step(rr.add(i), step),
                            ]
                        };

                        let (a1, a2, a3) = if s == 0 {
                            (x1, x2, x3)
                        } else {
                            (
                                multiply::<M>(x1, w1v, r_vec, mod_vec),
                                multiply::<M>(x2, w2v, r_vec, mod_vec),
                                multiply::<M>(x3, w3v, r_vec, mod_vec),
                            )
                        };

                        let a0pa2 = add_mod(x0, a2, add_modulus);
                        let a0na2 = sub_mod(x0, a2, add_modulus);
                        let a1pa3 = add_mod(a1, a3, add_modulus);
                        let a1na3 = sub_mod(a1, a3, add_modulus);
                        let a1na3imag = multiply::<M>(a1na3, imag_vec, r_vec, mod_vec);

                        let y0 = add_mod(a0pa2, a1pa3, add_modulus);
                        let y1 = sub_mod(a0pa2, a1pa3, add_modulus);
                        let y2 = add_mod(a0na2, a1na3imag, add_modulus);
                        let y3 = sub_mod(a0na2, a1na3imag, add_modulus);

                        unsafe {
                            store_step(ll.add(i), y0, step);
                            store_step(lr.add(i), y1, step);
                            store_step(rl.add(i), y2, step);
                            store_step(rr.add(i), y3, step);
                        }
                        i += step;
                    }
                    while i < half {
                        let [a0, a1, a2, a3] = unsafe {
                            [
                                *ll.add(i),
                                mul_scalar::<M>(*lr.add(i), w1),
                                mul_scalar::<M>(*rl.add(i), w2),
                                mul_scalar::<M>(*rr.add(i), w3),
                            ]
                        };
                        let a0pa2 = add_scalar::<M>(a0, a2);
                        let a0na2 = sub_scalar::<M>(a0, a2);
                        let a1pa3 = add_scalar::<M>(a1, a3);
                        let a1na3 = sub_scalar::<M>(a1, a3);
                        let a1na3imag = mul_scalar::<M>(a1na3, imag);
                        unsafe {
                            *ll.add(i) = add_scalar::<M>(a0pa2, a1pa3);
                            *lr.add(i) = sub_scalar::<M>(a0pa2, a1pa3);
                            *rl.add(i) = add_scalar::<M>(a0na2, a1na3imag);
                            *rr.add(i) = sub_scalar::<M>(a0na2, a1na3imag);
                        }
                        i += 1;
                    }
                    let rate = &M::INFO.rate3_packed[s.trailing_ones() as usize];
                    w1 = M::mod_mul(w1, rate[1]);
                    w2 = M::mod_mul(w2, rate[3]);
                    w3 = M::mod_mul(w3, rate[5]);
                }
                v >>= 2;
            }
            normalize::<M>(a);
        }

        #[inline]
        #[target_feature(enable = $feature)]
        pub fn intt_batch<M, const SINGLE: bool>(a: &mut [MInt<M>], width: usize)
        where
            M: Montgomery32NttModulus,
        {
            let width = if SINGLE { 1 } else { width };
            let n = a.len() / width;
            if n <= 1 {
                return;
            }
            let ptr = a.as_mut_ptr() as *mut u32;
            let a = unsafe { std::slice::from_raw_parts_mut(ptr, a.len()) };
            let mod_vec = splat(M::MOD as i32);
            let add_modulus = splat(if M::MOD < LAZY_THRESHOLD {
                M::MOD * 2
            } else {
                M::MOD
            } as i32);
            let r_vec = splat(M::R as i32);
            let iimag = M::INFO.inv_root[2];
            let iimag_vec = splat(iimag as i32);

            let mut v = 1;
            if width == 1 && a.len() >= 8 && M::MOD < LAZY_THRESHOLD {
                super::ntt_avx2::ntt_four_avx2::<M, true>(a);
                v = 4;
            }
            let limit = if n.trailing_zeros() & 1 == 1 {
                n / 2
            } else {
                n
            };
            while v < limit {
                let quarter = v * width;
                let step = if $lanes == 8 && SINGLE && quarter == 4 {
                    4
                } else {
                    $lanes
                };
                let mut w1 = M::N1;
                let mut w2 = w1;
                let mut w3 = w1;
                for (s, block) in a.chunks_exact_mut((v << 2) * width).enumerate() {
                    let base = block.as_mut_ptr();
                    let ll = base;
                    let [lr, rl, rr] = unsafe {
                        [
                            base.add(quarter),
                            base.add(quarter * 2),
                            base.add(quarter * 3),
                        ]
                    };

                    let w1v = splat(w1 as i32);
                    let w2v = splat(w2 as i32);
                    let w3v = splat(w3 as i32);

                    let mut i = 0;
                    while i + step <= quarter {
                        let [x0, x1, x2, x3] = unsafe {
                            [
                                load_step(ll.add(i), step),
                                load_step(lr.add(i), step),
                                load_step(rl.add(i), step),
                                load_step(rr.add(i), step),
                            ]
                        };

                        let a0pa1 = add_mod(x0, x1, add_modulus);
                        let a0na1 = sub_mod(x0, x1, add_modulus);
                        let a2pa3 = add_mod(x2, x3, add_modulus);
                        let a2na3 = sub_mod(x2, x3, add_modulus);
                        let a2na3iimag = multiply::<M>(a2na3, iimag_vec, r_vec, mod_vec);

                        let y0 = add_mod(a0pa1, a2pa3, add_modulus);
                        let y1 = add_mod(a0na1, a2na3iimag, add_modulus);
                        let y2 = sub_mod(a0pa1, a2pa3, add_modulus);
                        let y3 = sub_mod(a0na1, a2na3iimag, add_modulus);

                        let (y1, y2, y3) = if s == 0 {
                            (y1, y2, y3)
                        } else {
                            (
                                multiply::<M>(y1, w1v, r_vec, mod_vec),
                                multiply::<M>(y2, w2v, r_vec, mod_vec),
                                multiply::<M>(y3, w3v, r_vec, mod_vec),
                            )
                        };

                        unsafe {
                            store_step(ll.add(i), y0, step);
                            store_step(lr.add(i), y1, step);
                            store_step(rl.add(i), y2, step);
                            store_step(rr.add(i), y3, step);
                        }
                        i += step;
                    }
                    while i < quarter {
                        let [a0, a1, a2, a3] =
                            unsafe { [*ll.add(i), *lr.add(i), *rl.add(i), *rr.add(i)] };
                        let a0pa1 = add_scalar::<M>(a0, a1);
                        let a0na1 = sub_scalar::<M>(a0, a1);
                        let a2pa3 = add_scalar::<M>(a2, a3);
                        let a2na3iimag = mul_scalar::<M>(sub_scalar::<M>(a2, a3), iimag);
                        unsafe {
                            *ll.add(i) = add_scalar::<M>(a0pa1, a2pa3);
                            *lr.add(i) = mul_scalar::<M>(add_scalar::<M>(a0na1, a2na3iimag), w1);
                            *rl.add(i) = mul_scalar::<M>(sub_scalar::<M>(a0pa1, a2pa3), w2);
                            *rr.add(i) = mul_scalar::<M>(sub_scalar::<M>(a0na1, a2na3iimag), w3);
                        }
                        i += 1;
                    }
                    let rate = &M::INFO.inv_rate3_packed[s.trailing_ones() as usize];
                    w1 = M::mod_mul(w1, rate[1]);
                    w2 = M::mod_mul(w2, rate[3]);
                    w3 = M::mod_mul(w3, rate[5]);
                }
                v <<= 2;
            }
            if n.trailing_zeros() & 1 == 1 {
                let half = (n >> 1) * width;
                let step = if $lanes == 8 && SINGLE && half == 4 {
                    4
                } else {
                    $lanes
                };
                let mut i = 0;
                while i + step <= half {
                    let [x0, x1] = unsafe {
                        [
                            load_step(a.as_ptr().add(i), step),
                            load_step(a.as_ptr().add(half + i), step),
                        ]
                    };
                    let y0 = add_mod(x0, x1, add_modulus);
                    let y1 = sub_mod(x0, x1, add_modulus);
                    unsafe {
                        store_step(a.as_mut_ptr().add(i), y0, step);
                        store_step(a.as_mut_ptr().add(half + i), y1, step);
                    }
                    i += step;
                }
                while i < half {
                    let x0 = a[i];
                    let x1 = a[half + i];
                    a[i] = add_scalar::<M>(x0, x1);
                    a[half + i] = sub_scalar::<M>(x0, x1);
                    i += 1;
                }
            }
            let inv = M::mod_inv(<M as MIntConvert<u32>>::from(n as u32));
            let inv_vec = splat(inv as i32);
            let mut i = 0;
            while i + $lanes <= a.len() {
                let x = unsafe { load(a.as_ptr().add(i).cast()) };
                let y = mul_canon(x, inv_vec, r_vec, mod_vec);
                unsafe { store(a.as_mut_ptr().add(i).cast(), y) };
                i += $lanes;
            }
            while i < a.len() {
                a[i] = M::mod_mul(a[i], inv);
                i += 1;
            }
        }
    };
}
