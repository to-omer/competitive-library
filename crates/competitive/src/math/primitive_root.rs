use super::{
    BarrettReduction, Xorshift, montgomery_reduction64::MontgomeryReduction64,
    prime_factors_flatten, prime_factors_flatten_batch,
};

pub fn primitive_root(p: u64) -> u64 {
    primitive_root_with_factors(p, prime_factors_flatten(p - 1))
}

pub fn primitive_roots(values: impl IntoIterator<Item = u64>) -> Vec<u64> {
    let values: Vec<_> = values.into_iter().collect();
    let factors = prime_factors_flatten_batch(values.iter().map(|p| p - 1));
    values
        .into_iter()
        .zip(factors)
        .map(|(p, factors)| primitive_root_with_factors(p, factors))
        .collect()
}

pub fn check_primitive_root(
    g: u64,
    phi: u64,
    br: &BarrettReduction<u128>,
    pf: &[(u64, u32)],
) -> bool {
    pf.iter()
        .all(|&(q, _)| power(g as u128, phi / q, 1, |a, b| br.rem(a * b)) > 1)
}

fn primitive_root_with_factors(p: u64, mut factors: Vec<u64>) -> u64 {
    if p == 2 {
        return 1;
    }
    factors.dedup();
    let mont = MontgomeryReduction64::new(p);
    let one = p.wrapping_neg() % p;
    let check = |g| {
        if p < 1 << 62 {
            montgomery_generator::<true>(g, p, one, &mont, &factors)
        } else {
            montgomery_generator::<false>(g, p, one, &mont, &factors)
        }
    };
    for g in 2..=3.min(p - 1) {
        if check(g) {
            return g;
        }
    }
    let mut rng = Xorshift::default();
    loop {
        let g = ((rng.rand64() as u128 * (p - 2) as u128) >> 64) as u64 + 2;
        if check(g) {
            return g;
        }
    }
}

fn montgomery_generator<const LAZY: bool>(
    g: u64,
    p: u64,
    one: u64,
    mont: &MontgomeryReduction64,
    factors: &[u64],
) -> bool {
    let base = (g as u128 * one as u128 % p as u128) as u64;
    factors.iter().all(|&q| {
        let result = power(base, (p - 1) / q, one, |a, b| mont.mul::<LAZY>(a, b));
        result != one && (!LAZY || result != one + p)
    })
}

fn power<T>(mut x: T, mut exponent: u64, mut result: T, mul: impl Fn(T, T) -> T) -> T
where
    T: Copy,
{
    while exponent > 0 {
        if exponent & 1 != 0 {
            result = mul(result, x);
        }
        x = mul(x, x);
        exponent >>= 1;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::{PrimeList, prime_factors};

    #[test]
    fn test_primitive_root() {
        let primes: Vec<_> = PrimeList::new(1000).primes().map(u64::from).collect();
        let roots = primitive_roots(primes.iter().copied());
        assert_eq!(roots.len(), primes.len());
        for (p, root) in primes.into_iter().zip(roots) {
            for g in [primitive_root(p), root] {
                let mut powers = vec![false; p as usize];
                let mut x = 1;
                for _ in 0..p - 1 {
                    assert!(!powers[x as usize]);
                    powers[x as usize] = true;
                    x = x * g % p;
                }
                assert_eq!(x, 1);
                assert!(powers[1..].iter().all(|&seen| seen));
            }
        }
    }

    #[test]
    fn test_check_primitive_root() {
        let mut rng = Xorshift::default();
        let primes: Vec<_> = PrimeList::new(30).primes().skip(1).map(u64::from).collect();
        for _ in 0..1000 {
            let p = primes[rng.random(0..primes.len())];
            let exponent = rng.random(1..=3);
            let n = p.pow(exponent);
            let phi = n - n / p;
            let factors = prime_factors(phi);
            let br = BarrettReduction::<u128>::new(n as _);
            let g = rng.random(1..n);
            if g % p == 0 {
                continue;
            }
            let mut x = 1;
            let order = (1..=phi)
                .find(|_| {
                    x = x * g % n;
                    x == 1
                })
                .unwrap();
            assert_eq!(check_primitive_root(g, phi, &br, &factors), order == phi);
        }
    }

    #[test]
    fn test_primitive_root_large() {
        // 939787785641256659 - 1 = 2 * 482224801 * 974429129 reaches the batched ECM range.
        let primes = [
            939_787_785_641_256_659,
            (1 << 62) + 135,
            18_446_744_073_709_551_557,
        ];
        let roots = primitive_roots(primes);
        for (p, root) in primes.into_iter().zip(roots) {
            for g in [primitive_root(p), root] {
                assert!((1..p).contains(&g));
                for (q, _) in prime_factors(p - 1) {
                    let order_divisor = power(g as u128, (p - 1) / q, 1, |a, b| a * b % p as u128);
                    assert_ne!(order_divisor, 1, "{p} {g} {q}");
                }
            }
        }
    }
}
