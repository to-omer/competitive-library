use super::super::{append_factors, factor_near_square, is_prime, pollard_rho, trial_division};
use super::{MontgomeryReduction64, PLAN, Point, SIGMAS, START, STEP, gcd, suyama_curve};
use std::{arch::x86_64::*, collections::VecDeque};

const MASK: u64 = (1 << 31) - 1;

#[derive(Clone, Copy)]
struct Task {
    index: usize,
    modulus: u64,
    attempt: usize,
}

#[inline]
#[target_feature(enable = "avx512f")]
fn compare_avx512(a: __m512i, b: __m512i) -> __m512i {
    _mm512_maskz_set1_epi64(_mm512_cmpgt_epi64_mask(a, b), -1)
}

macro_rules! ecm_batch {
    ($module:ident, $isa:literal, $register:ty, $width:literal,
     $add:path, $sub:path, $and:path, $gt:path, $shr:path, $mul:path, $fill:path) => {
        pub mod $module {
            use super::*;

            const WIDTH: usize = $width;
            type Lanes = [u64; WIDTH];

            #[derive(Clone, Copy)]
            struct Vector($register);

            impl Vector {
                #[inline]
                #[target_feature(enable = $isa)]
                fn add(self, rhs: Self) -> Self {
                    Self($add(self.0, rhs.0))
                }
                #[inline]
                #[target_feature(enable = $isa)]
                fn sub(self, rhs: Self) -> Self {
                    Self($sub(self.0, rhs.0))
                }
                #[inline]
                #[target_feature(enable = $isa)]
                fn and(self, rhs: Self) -> Self {
                    Self($and(self.0, rhs.0))
                }
                #[inline]
                #[target_feature(enable = $isa)]
                fn gt(self, rhs: Self) -> Self {
                    Self($gt(self.0, rhs.0))
                }
                #[inline]
                #[target_feature(enable = $isa)]
                fn high(self) -> Self {
                    Self($shr(self.0))
                }
                #[inline]
                #[target_feature(enable = $isa)]
                fn mul_low(self, rhs: Self) -> Self {
                    Self($mul(self.0, rhs.0))
                }
                #[inline]
                #[target_feature(enable = $isa)]
                fn splat(x: u64) -> Self {
                    Self($fill(x as i64))
                }
                #[inline]
                #[target_feature(enable = $isa)]
                fn from_lanes(lanes: Lanes) -> Self {
                    // SAFETY: The register and array have the same 64-bit lane layout.
                    Self(unsafe { std::mem::transmute::<Lanes, $register>(lanes) })
                }
                #[inline]
                #[target_feature(enable = $isa)]
                fn lanes(self) -> Lanes {
                    // SAFETY: Every 64-bit bit pattern is a valid array element.
                    unsafe { std::mem::transmute::<$register, Lanes>(self.0) }
                }
            }

            struct Curve {
                modulus_low: Vector,
                modulus_high: Vector,
                twice_modulus: Vector,
                inverse: Vector,
                a24: Vector,
            }

            impl Curve {
                #[inline]
                #[target_feature(enable = $isa)]
                fn mul(&self, a: Vector, b: Vector) -> Vector {
                    // With n < 2^60 and a,b < 2n, ab < n*2^62, so REDC returns < 2n.
                    // At radix 2^31 the first carry numerator is < 2^63. The second
                    // is < 3*2^62 since a1,b1 < 2^30 and modulus_high < 2^29.
                    let mask = Vector::splat(MASK);
                    let (a0, a1) = (a.and(mask), a.high());
                    let (b0, b1) = (b.and(mask), b.high());
                    let low = a0.mul_low(b0);
                    let q0 = low.mul_low(self.inverse).and(mask);
                    let mid = low
                        .add(q0.mul_low(self.modulus_low))
                        .high()
                        .add(a0.mul_low(b1))
                        .add(a1.mul_low(b0))
                        .add(q0.mul_low(self.modulus_high));
                    let q1 = mid.mul_low(self.inverse).and(mask);
                    mid.add(q1.mul_low(self.modulus_low))
                        .high()
                        .add(a1.mul_low(b1))
                        .add(q1.mul_low(self.modulus_high))
                }

                #[inline]
                #[target_feature(enable = $isa)]
                fn sum(&self, a: Vector, b: Vector) -> Vector {
                    let sum = a.add(b);
                    let limit = self.twice_modulus.sub(Vector::splat(1));
                    sum.sub(sum.gt(limit).and(self.twice_modulus))
                }

                #[inline]
                #[target_feature(enable = $isa)]
                fn sub(&self, a: Vector, b: Vector) -> Vector {
                    a.sub(b).add(b.gt(a).and(self.twice_modulus))
                }

                curve_ladder!(Vector, inline, target_feature(enable = $isa));
            }

            #[target_feature(enable = $isa)]
            fn find_factors(tasks: [Option<Task>; WIDTH]) -> Lanes {
                let mut found = [0; WIDTH];
                let mut viable = [false; WIDTH];
                let mut lanes = [[0; WIDTH]; 4];
                let moduli = tasks.map(|task| task.map_or(29, |task| task.modulus));
                for (i, task) in tasks.into_iter().enumerate() {
                    let Some(task) = task else { continue };
                    let n = task.modulus;
                    match suyama_curve(n, SIGMAS[task.attempt]) {
                        Ok((x, z, a24)) => {
                            let encode = |x| ((u128::from(x) << 62) % u128::from(n)) as u64;
                            for (column, value) in lanes.iter_mut().zip([
                                negative_inverse(n),
                                encode(a24),
                                encode(x),
                                encode(z),
                            ]) {
                                column[i] = value;
                            }
                            viable[i] = true;
                        }
                        Err(d) if d < n => found[i] = d,
                        Err(_) => {}
                    }
                }
                let [inverse, a24, x, z] = lanes.map(|lane| Vector::from_lanes(lane));
                let modulus = Vector::from_lanes(moduli);
                let curve = Curve {
                    modulus_low: modulus.and(Vector::splat(MASK)),
                    modulus_high: modulus.high(),
                    twice_modulus: modulus.add(modulus),
                    inverse,
                    a24,
                };
                let mut point = (x, z);
                for &power in &PLAN.0 {
                    point = curve.scale(point, power);
                }
                if collect_divisors(moduli, point.1.lanes(), &mut viable, &mut found) {
                    return found;
                }

                let small = curve.odd_multiples(point);
                let jump = curve.double(small[STEP / 4]);
                let (mut large, mut next) = (jump, curve.double(jump));
                let mut product = Vector::splat(1);
                for (center, mut distances) in PLAN.1.iter().copied().enumerate().skip(1) {
                    while distances != 0 {
                        let (x, z) = small[distances.trailing_zeros() as usize / 2];
                        let difference = curve.sub(curve.mul(x, large.1), curve.mul(z, large.0));
                        product = curve.mul(product, difference);
                        distances &= distances - 1;
                    }
                    if center.is_multiple_of(16) {
                        if collect_divisors(moduli, product.lanes(), &mut viable, &mut found) {
                            return found;
                        }
                        product = Vector::splat(1);
                    }
                    (large, next) = (next, curve.add(next, jump, large));
                }
                collect_divisors(moduli, product.lanes(), &mut viable, &mut found);
                found
            }

            #[target_feature(enable = $isa)]
            pub fn factorize(values: impl IntoIterator<Item = u64>) -> Vec<Vec<u64>> {
                let (mut factors, mut pending) = prepare(values);
                while !pending.is_empty() {
                    let tasks = std::array::from_fn(|_| pending.pop_front());
                    for (task, divisor) in tasks.into_iter().zip(find_factors(tasks)) {
                        if let Some(task) = task {
                            finish(task, divisor, &mut factors, &mut pending);
                        }
                    }
                }
                factors
            }

            #[cfg(test)]
            #[target_feature(enable = $isa)]
            pub fn check_products() {
                let n: Lanes = std::array::from_fn(|i| (1 << 60) - 2 * i as u64 - 1);
                let a = n.map(|n| 2 * n - 1);
                let b = n.map(|n| 2 * n - 3);
                let modulus = Vector::from_lanes(n);
                let inverse = Vector::from_lanes(n.map(negative_inverse));
                let curve = Curve {
                    modulus_low: modulus.and(Vector::splat(MASK)),
                    modulus_high: modulus.high(),
                    twice_modulus: modulus.add(modulus),
                    inverse,
                    a24: Vector::splat(0),
                };
                let products = curve
                    .mul(Vector::from_lanes(a), Vector::from_lanes(b))
                    .lanes();
                for i in 0..WIDTH {
                    let n = n[i] as u128;
                    let r = products[i] as u128;
                    assert!(r < 2 * n);
                    assert_eq!((r << 62) % n, a[i] as u128 * b[i] as u128 % n);
                }
            }
        }
    };
}

ecm_batch!(
    avx2,
    "avx2",
    __m256i,
    4,
    _mm256_add_epi64,
    _mm256_sub_epi64,
    _mm256_and_si256,
    _mm256_cmpgt_epi64,
    _mm256_srli_epi64::<31>,
    _mm256_mul_epu32,
    _mm256_set1_epi64x
);
ecm_batch!(
    avx512,
    "avx512f",
    __m512i,
    8,
    _mm512_add_epi64,
    _mm512_sub_epi64,
    _mm512_and_si512,
    compare_avx512,
    _mm512_srli_epi64::<31>,
    _mm512_mul_epu32,
    _mm512_set1_epi64
);

#[inline]
fn negative_inverse(n: u64) -> u64 {
    let mut inverse = n;
    for _ in 0..4 {
        inverse = inverse.wrapping_mul(2u64.wrapping_sub(n.wrapping_mul(inverse)));
    }
    // For odd n, n² = 1 mod 8. Four Newton steps give 48 correct bits.
    inverse.wrapping_neg() & MASK
}

fn prepare(values: impl IntoIterator<Item = u64>) -> (Vec<Vec<u64>>, VecDeque<Task>) {
    let mut factors = Vec::new();
    let mut pending = VecDeque::new();
    for value in values {
        let (n, mut row) = trial_division(value);
        if (START..1 << 60).contains(&n) {
            if is_prime(n) {
                row.push(n);
            } else if let Some(d) = factor_near_square(n) {
                append_factors(d, &mut row);
                append_factors(n / d, &mut row);
            } else {
                pending.push_back(Task {
                    index: factors.len(),
                    modulus: n,
                    attempt: 0,
                });
            }
        } else {
            append_factors(n, &mut row);
        }
        row.sort_unstable();
        factors.push(row);
    }
    (factors, pending)
}

#[inline]
fn collect_divisors<const WIDTH: usize>(
    moduli: [u64; WIDTH],
    products: [u64; WIDTH],
    viable: &mut [bool; WIDTH],
    found: &mut [u64; WIDTH],
) -> bool {
    for i in 0..WIDTH {
        if viable[i] {
            let d = gcd(moduli[i], products[i]);
            if 1 < d && d < moduli[i] {
                found[i] = d;
                viable[i] = false;
            }
        }
    }
    !viable.iter().any(|&lane| lane)
}

fn finish(
    mut task: Task,
    mut divisor: u64,
    factors: &mut [Vec<u64>],
    pending: &mut VecDeque<Task>,
) {
    let n = task.modulus;
    if divisor == 0 {
        task.attempt += 1;
        if task.attempt < SIGMAS.len() {
            pending.push_back(task);
            return;
        }
        divisor = pollard_rho::<true>(n, &MontgomeryReduction64::new(n));
    }
    let row = &mut factors[task.index];
    append_factors(divisor, row);
    append_factors(n / divisor, row);
    row.sort_unstable();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_montgomery_products_at_bound() {
        if is_x86_feature_detected!("avx2") {
            // SAFETY: The CPU supports AVX2.
            unsafe { avx2::check_products() };
        }
        if is_x86_feature_detected!("avx512f") {
            // SAFETY: The CPU supports AVX-512F.
            unsafe { avx512::check_products() };
        }
    }
}
