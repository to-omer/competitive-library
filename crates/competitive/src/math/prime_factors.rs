use super::{Xorshift, gcd, is_prime, montgomery_reduction64::MontgomeryReduction64};

mod ecm;

pub fn prime_factors_flatten(n: u64) -> Vec<u64> {
    let (n, mut res) = trial_division(n);
    append_factors(n, &mut res);
    res.sort_unstable();
    res
}

pub fn prime_factors_flatten_batch(values: impl IntoIterator<Item = u64>) -> Vec<Vec<u64>> {
    #[cfg(target_arch = "x86_64")]
    {
        if is_x86_feature_detected!("avx512f") {
            // SAFETY: The CPU supports AVX-512F.
            return unsafe { ecm::avx512::factorize(values) };
        }
        if is_x86_feature_detected!("avx2") {
            // SAFETY: The CPU supports AVX2.
            return unsafe { ecm::avx2::factorize(values) };
        }
    }
    values.into_iter().map(prime_factors_flatten).collect()
}

pub fn prime_factors(n: u64) -> Vec<(u64, u32)> {
    let mut res = Vec::new();
    for a in prime_factors_flatten(n) {
        if let Some((p, len)) = res.last_mut()
            && p == &a
        {
            *len += 1;
            continue;
        }
        res.push((a, 1));
    }
    res
}

pub fn divisors(n: u64) -> Vec<u64> {
    let mut d = vec![1u64];
    for (p, c) in prime_factors(n) {
        let k = d.len();
        let mut acc = 1;
        for _ in 0..c {
            acc *= p;
            for i in 0..k {
                d.push(d[i] * acc);
            }
        }
    }
    d.sort_unstable();
    d
}

pub fn euler_phi(n: u64) -> u64 {
    prime_factors(n).into_iter().fold(n, |x, (p, _)| x - x / p)
}

pub fn moebius(n: u64) -> i8 {
    let factors = prime_factors(n);
    if n == 0 || factors.iter().any(|&(_, c)| c > 1) {
        0
    } else {
        1 - 2 * (factors.len() as i8 & 1)
    }
}

fn trial_division(mut n: u64) -> (u64, Vec<u64>) {
    if n == 0 {
        return (1, vec![]);
    }
    let k = n.trailing_zeros();
    let mut res = vec![2; k as usize];
    n >>= k;
    for p in [3, 5, 7, 11, 13, 17, 19, 23] {
        while n.is_multiple_of(p) {
            res.push(p);
            n /= p;
        }
    }
    (n, res)
}

fn append_factors(n: u64, res: &mut Vec<u64>) {
    if n != 1 {
        let mut pending = vec![n];
        while let Some(n) = pending.pop() {
            if let Some(d) = find_factor(n) {
                pending.push(d);
                pending.push(n / d);
            } else {
                res.push(n);
            }
        }
    }
}

fn factor_near_square(n: u64) -> Option<u64> {
    let root = n.isqrt();
    let delta = n - root * root;
    if delta == 0 {
        return Some(root);
    }
    // Compute (root + 1)^2 - n without overflowing when root + 1 is 2^32.
    let delta = 2 * root + 1 - delta;
    let d = delta.isqrt();
    (d * d == delta).then_some(root + 1 - d)
}

fn find_factor(n: u64) -> Option<u64> {
    if is_prime(n) {
        return None;
    }
    if let Some(d) = factor_near_square(n) {
        return Some(d);
    }
    let mont = MontgomeryReduction64::new(n);
    Some(if n < 1 << 61 {
        ecm::find_factor::<true>(n, &mont).unwrap_or_else(|| pollard_rho::<true>(n, &mont))
    } else {
        ecm::find_factor::<false>(n, &mont).unwrap_or_else(|| pollard_rho::<false>(n, &mont))
    })
}

fn pollard_rho<const LAZY: bool>(n: u64, mont: &MontgomeryReduction64) -> u64 {
    const BATCH: usize = 1024;
    let mut rng = Xorshift::default();
    let mut seeds = [0, 1];
    let mut constants = [1, 2];
    // Lazy iterates and products stay below 2n, so this difference is in (0, 4n).
    // The batched product is below 8n² < n * 2^64 and reduces back below 2n.
    let diff = |x: u64, y: u64| if LAZY { x + 2 * n - y } else { x.abs_diff(y) };
    loop {
        let mut y = seeds;
        'rounds: for power in 5..=20 {
            let width = 1 << power;
            let x = y;
            for _ in 0..width / 2 {
                for i in 0..2 {
                    y[i] = rho_step::<LAZY>(mont, n, y[i], constants[i]);
                }
            }
            for offset in (0..width).step_by(BATCH) {
                let saved = y;
                let mut product = [1; 2];
                for _ in 0..BATCH.min(width - offset) {
                    for i in 0..2 {
                        y[i] = rho_step::<LAZY>(mont, n, y[i], constants[i]);
                        product[i] = mont.mul::<LAZY>(product[i], diff(x[i], y[i]));
                    }
                }
                let mut stalled = false;
                for i in 0..2 {
                    let mut g = gcd(product[i], n);
                    if g == 1 {
                        continue;
                    }
                    if g == n {
                        let mut z = saved[i];
                        loop {
                            z = rho_step::<LAZY>(mont, n, z, constants[i]);
                            g = gcd(diff(x[i], z), n);
                            if g != 1 {
                                break;
                            }
                        }
                    }
                    if g != n {
                        return g;
                    }
                    stalled = true;
                }
                if stalled {
                    break 'rounds;
                }
            }
        }
        let bound = if LAZY { n / 16 } else { n - 1 };
        for i in 0..2 {
            seeds[i] = ((rng.rand64() as u128 * n as u128) >> 64) as u64;
            constants[i] = ((rng.rand64() as u128 * bound as u128) >> 64) as u64 + 1;
        }
    }
}

#[inline]
fn rho_step<const LAZY: bool>(mont: &MontgomeryReduction64, n: u64, x: u64, c: u64) -> u64 {
    let square = mont.mul::<LAZY>(x, x);
    // With x < 2n and n < 2^61, the high half of x² is below n/2.
    // The lazy reduction adds at most n, so square + c < 25n/16 when c <= n/16.
    // The initial constants 1 and 2 also satisfy this bound after trial division.
    if LAZY || square < n - c {
        square + c
    } else {
        square - (n - c)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::Xorshift;

    pub fn naive_divisors(n: u64) -> Vec<u64> {
        let mut res = vec![];
        for i in 1..(n as f32).sqrt() as u64 + 1 {
            if n.is_multiple_of(i) {
                res.push(i);
                if i * i != n {
                    res.push(n / i);
                }
            }
        }
        res.sort_unstable();
        res
    }

    #[test]
    fn test_prime_factors_rho() {
        const Q: usize = 2_000;
        let mut rng = Xorshift::default();
        for _ in 0..Q {
            let x = rng.rand64();
            let factors = prime_factors_flatten(x);
            assert!(factors.iter().all(|&p| is_prime(p)));
            let p = factors.into_iter().product::<u64>();
            assert_eq!(x, p);
        }
    }

    #[test]
    fn test_divisors() {
        let mut rng = Xorshift::default();
        for n in (1..1000).chain(rng.random_iter(1..=20000000).take(100)) {
            assert_eq!(divisors(n), naive_divisors(n));
        }
    }

    #[test]
    fn test_prime_factors_boundaries() {
        for (p, q) in [
            (4_294_967_291, 4_294_967_291),
            (4_294_967_029, 4_294_967_563),
            (1_000_003, 17_592_109),
            (1_000_003, 17_592_193),
            (1_000_000_007, 2_305_842_971),
            (1_000_000_007, 2_305_843_037),
        ] {
            assert_eq!(prime_factors_flatten(p * q), [p, q]);
        }
        assert_eq!((4_294_967_029u64 * 4_294_967_563).isqrt(), u32::MAX as u64);
    }

    #[test]
    fn test_ecm_fallback() {
        let (p, q) = (868_636_921, 1_151_228_977);
        let n = p * q;
        let mont = MontgomeryReduction64::new(n);
        assert_eq!(ecm::find_factor::<true>(n, &mont), None);
        assert_eq!(prime_factors_flatten(n), [p, q]);
    }

    #[test]
    fn test_rho_lazy_bound() {
        let n = (1 << 61) - 47;
        let x = 2 * n - 1;
        let c = n / 16;
        let mont = MontgomeryReduction64::new(n);
        let y = rho_step::<true>(&mont, n, x, c);
        let residue = (1u128 << 64) % n as u128;
        let z = mont.mul::<true>(x, 4 * n - 1);
        assert!(3 * n / 2 < y && y < 2 * n);
        assert_eq!(
            y as u128 * residue % n as u128,
            (x as u128 * x as u128 + c as u128 * residue) % n as u128
        );
        assert!(z < 2 * n);
        assert_eq!(
            z as u128 * residue % n as u128,
            x as u128 * (4 * n - 1) as u128 % n as u128
        );
    }

    #[test]
    fn test_prime_factors_flatten_batch() {
        let inputs = [
            868_636_921 * 1_151_228_977,
            0,
            1,
            u64::MAX,
            2 * 348_309_041 * 841_750_079,
            1_000_003 * 17_592_109,
            999_999_929 * 1_000_000_007,
            999_999_937 * 1_000_000_009,
            923_729_809 * 1_018_509_197,
            2 * 19 * 89,
            1_000_003 * 17_592_193,
            4_294_967_029 * 4_294_967_563,
            1_000_000_007 * 1_152_921_491,
            1_000_000_007 * 1_152_921_503,
            1_000_000_007 * 2_305_843_037,
            4_294_967_291 * 4_294_967_291,
            999_000_017 * 1_000_000_007,
            868_636_921 * 1_151_228_977,
        ];
        let expected: Vec<_> = inputs.into_iter().map(prime_factors_flatten).collect();
        for len in [0, 1, 3, 4, 7, 8, inputs.len()] {
            assert_eq!(
                prime_factors_flatten_batch(inputs[..len].iter().copied()),
                expected[..len]
            );
        }
    }

    #[test]
    fn test_euler_phi_moebius() {
        let n = 5120;
        let mut mu = vec![0i8; n + 1];
        for i in 1..=n {
            let sum: i8 = (1..i).filter(|d| i % d == 0).map(|d| mu[d]).sum();
            mu[i] = i8::from(i == 1) - sum;
            let phi = (1..=i as u64).filter(|&j| gcd(j, i as u64) == 1).count() as u64;
            assert_eq!(euler_phi(i as u64), phi);
            assert_eq!(moebius(i as u64), mu[i]);
        }
        // Squares of primes above the precision of f32 and of 32-bit integers.
        for (p, q) in [
            (16_777_259u64, 16_777_289u64),
            (4_294_967_291, 4_294_967_279),
        ] {
            assert_eq!(euler_phi(p * p), p * p - p);
            assert_eq!(euler_phi(p * q), (p - 1) * (q - 1));
            assert_eq!(moebius(p), -1);
            assert_eq!(moebius(p * p), 0);
            assert_eq!(moebius(p * q), 1);
        }
    }
}
