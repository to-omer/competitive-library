use super::{MontgomeryReduction64, gcd};

type Point<T> = (T, T);

struct Curve<'a, const LAZY: bool> {
    mont: &'a MontgomeryReduction64,
    modulus: u64,
    a24: u64,
}

const STEP: usize = 150;
const BOUND: usize = 8000;
const START: u64 = 1 << 44;
const SIGMAS: [u64; 12] = [6, 10, 13, 19, 29, 38, 42, 49, 56, 67, 71, 87];
// Sieve to BOUND. Store the largest prime powers below the first-stage bound,
// then group the remaining primes by their unsigned distance from the nearest multiple of STEP.
static PLAN: ([u16; 62], [u128; (BOUND + STEP / 2) / STEP + 1]) = {
    let mut composite = [false; BOUND + 1];
    let mut powers = [0; 62];
    let mut distances = [0; (BOUND + STEP / 2) / STEP + 1];
    let mut count = 0;
    let mut p = 2;
    while p <= BOUND {
        if !composite[p] {
            let mut multiple = p * p;
            while multiple <= BOUND {
                composite[multiple] = true;
                multiple += p;
            }
            if p <= 300 {
                let mut power = p;
                while power * p <= 300 {
                    power *= p;
                }
                powers[count] = power as u16;
                count += 1;
            } else {
                let center = (p + STEP / 2) / STEP;
                distances[center] |= 1 << p.abs_diff(center * STEP);
            }
        }
        p += 1;
    }
    assert!(count == powers.len());
    (powers, distances)
};

pub fn find_factor<const LAZY: bool>(n: u64, mont: &MontgomeryReduction64) -> Option<u64> {
    if n < START {
        return None;
    }
    let encode = |x| ((u128::from(x) << 64) % u128::from(n)) as u64;
    for sigma in SIGMAS.into_iter().take(8) {
        let (x, z, a24) = match suyama_curve(n, sigma) {
            Ok(curve) => curve,
            Err(g) => {
                if g < n {
                    return Some(g);
                }
                continue;
            }
        };
        let curve = Curve::<LAZY> {
            mont,
            modulus: if LAZY { 2 * n } else { n },
            a24: encode(a24),
        };
        let mut point = (encode(x), encode(z));
        for &power in &PLAN.0 {
            point = curve.scale(point, power);
        }
        let g = gcd(n, point.1);
        if g == n {
            continue;
        }
        if g != 1 {
            return Some(g);
        }
        let small = curve.odd_multiples(point);
        let jump = curve.double(small[STEP / 4]);
        let (mut large, mut next) = (jump, curve.double(jump));
        let mut product = 1;
        for (center, mut distances) in PLAN.1.iter().copied().enumerate().skip(1) {
            while distances != 0 {
                let (x, z) = small[distances.trailing_zeros() as usize / 2];
                let difference = curve.sub(curve.mul(x, large.1), curve.mul(z, large.0));
                product = curve.mul(product, difference);
                distances &= distances - 1;
            }
            if center.is_multiple_of(16) {
                let g = gcd(n, product);
                if 1 < g && g < n {
                    return Some(g);
                }
                product = 1;
            }
            (large, next) = (next, curve.add(next, jump, large));
        }
        let g = gcd(n, product);
        if 1 < g && g < n {
            return Some(g);
        }
    }
    None
}

fn suyama_curve(n: u64, sigma: u64) -> Result<(u64, u64, u64), u64> {
    let u = sigma * sigma - 5;
    let v = 4 * sigma;
    let x = u * u * u;
    let denominator = 16 * x * v;
    let numerator = (v as i128 - u as i128).pow(3) * (3 * u + v) as i128;
    let (mut a, mut b) = (denominator as i64, (n % denominator) as i64);
    let (mut s, mut t) = (0, 1);
    while b != 0 {
        let q = a / b;
        (a, b) = (b, a - q * b);
        (s, t) = (t, s - q * t);
    }
    let g = a as u64;
    if g != 1 {
        return Err(g);
    }
    // If k * n = -1 mod denominator, (k * n + 1) / denominator is its inverse mod n.
    let k = (-s).rem_euclid(denominator as i64) as u128;
    let inverse = ((k * n as u128 + 1) / denominator as u128) as i128;
    let a24 = (inverse * numerator).rem_euclid(n as i128) as u64;
    Ok((x, v * v * v, a24))
}

macro_rules! curve_ladder {
    ($value:ty $(, $attr:meta)*) => {
    $(#[$attr])*
    fn square(&self, a: $value) -> $value {
        self.mul(a, a)
    }

    $(#[$attr])*
    fn double(&self, (x, z): Point<$value>) -> Point<$value> {
        let a = self.square(self.sum(x, z));
        let b = self.square(self.sub(x, z));
        let gap = self.sub(a, b);
        (
            self.mul(a, b),
            self.mul(gap, self.sum(b, self.mul(self.a24, gap))),
        )
    }

    $(#[$attr])*
    fn add(
        &self,
        (x, z): Point<$value>,
        (u, v): Point<$value>,
        (dx, dz): Point<$value>,
    ) -> Point<$value> {
        let a = self.mul(self.sum(x, z), self.sub(u, v));
        let b = self.mul(self.sub(x, z), self.sum(u, v));
        (
            self.mul(dz, self.square(self.sum(a, b))),
            self.mul(dx, self.square(self.sub(a, b))),
        )
    }

    $(#[$attr])*
    fn scale(&self, point: Point<$value>, k: u16) -> Point<$value> {
        let (mut low, mut high) = (point, self.double(point));
        for bit in (1..15 - k.leading_zeros()).rev() {
            let mid = self.add(low, high, point);
            if k >> bit & 1 == 0 {
                (low, high) = (self.double(low), mid);
            } else {
                (low, high) = (mid, self.double(high));
            }
        }
        if k & 1 == 0 {
            self.double(low)
        } else {
            self.add(low, high, point)
        }
    }

    $(#[$attr])*
    fn odd_multiples(&self, point: Point<$value>) -> [Point<$value>; STEP / 4 + 1] {
        // Stage-two primes are odd and centers are even. STEP/2 is odd too.
        let twice = self.double(point);
        let mut points = [point; STEP / 4 + 1];
        points[1] = self.add(twice, point, point);
        for i in 2..points.len() {
            points[i] = self.add(points[i - 1], twice, points[i - 2]);
        }
        points
    }
    };
}

impl<const LAZY: bool> Curve<'_, LAZY> {
    fn sum(&self, a: u64, b: u64) -> u64 {
        if a < self.modulus - b {
            a + b
        } else {
            a - (self.modulus - b)
        }
    }

    fn sub(&self, a: u64, b: u64) -> u64 {
        if a >= b { a - b } else { self.modulus - b + a }
    }

    fn mul(&self, a: u64, b: u64) -> u64 {
        self.mont.mul::<LAZY>(a, b)
    }

    curve_ladder!(u64);
}

#[cfg(target_arch = "x86_64")]
mod simd;
#[cfg(target_arch = "x86_64")]
pub use self::simd::{avx2, avx512};
