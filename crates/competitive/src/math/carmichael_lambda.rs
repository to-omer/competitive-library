use super::{PrimeList, euler_phi, gcd, lcm, mod_pow, prime_factors};

pub fn carmichael_lambda(m: u64) -> u64 {
    assert!(m > 0);
    if m <= u32::MAX as u64 {
        struct Block {
            primes: [u32; 32],
            inverses: [u32; 32],
            limits: [u32; 32],
        }
        static PRIMES: std::sync::LazyLock<Vec<Block>> = std::sync::LazyLock::new(|| {
            let list = PrimeList::new(u16::MAX as u32);
            let mut iter = list.primes().skip(1);
            (0..(list.len() - 1).div_ceil(32))
                .map(|_| {
                    // The padding value is divisible by 3, removed in the first block.
                    let primes = std::array::from_fn(|_| iter.next().unwrap_or(u16::MAX as u32));
                    let inverses = primes.map(|p| {
                        let mut inv = p;
                        for _ in 0..4 {
                            inv = inv.wrapping_mul(2u32.wrapping_sub(p.wrapping_mul(inv)));
                        }
                        inv
                    });
                    Block {
                        primes,
                        inverses,
                        limits: primes.map(|p| u32::MAX / p),
                    }
                })
                .collect()
        });
        let mut n = m as u32;
        let twos = n.trailing_zeros();
        let mut lambda = 1 << twos.saturating_sub(if twos >= 3 { 2 } else { 1 });
        n >>= twos;
        for block in PRIMES.iter() {
            if block.primes[0] * block.primes[0] > n {
                break;
            }
            // For odd p, n is divisible by p iff n/p modulo 2^32 fits in [0, MAX/p].
            let mut hits = 0u32;
            for i in 0..32 {
                let q = n.wrapping_mul(block.inverses[i]);
                hits |= u32::from(q <= block.limits[i]) << i;
            }
            while hits != 0 {
                let i = hits.trailing_zeros() as usize;
                hits &= hits - 1;
                let p = block.primes[i];
                let inv = block.inverses[i];
                n = n.wrapping_mul(inv);
                let mut part = p - 1;
                while n.wrapping_mul(inv) <= block.limits[i] {
                    n = n.wrapping_mul(inv);
                    part *= p;
                }
                lambda = lcm(lambda, part as u64);
            }
        }
        return if n == 1 {
            lambda
        } else {
            lcm(lambda, (n - 1) as u64)
        };
    }
    prime_factors(m).into_iter().fold(1, |lambda, (p, e)| {
        let period = if p == 2 && e >= 3 {
            1 << (e - 2)
        } else {
            (p - 1) * p.pow(e - 1)
        };
        lcm(lambda, period)
    })
}

pub fn multiplicative_order(a: u64, m: u64) -> Option<u64> {
    if gcd(a, m) != 1 {
        return None;
    }
    let mut order = carmichael_lambda(m);
    for (q, e) in prime_factors(order) {
        for _ in 0..e {
            if mod_pow(a, order / q, m) != 1 {
                break;
            }
            order /= q;
        }
    }
    Some(order)
}

pub fn is_primitive_root(a: u64, m: u64) -> bool {
    multiplicative_order(a, m) == Some(euler_phi(m))
}

/// A tower of height b, with the empty tower and 0^0 both equal to 1.
pub fn mod_tetration(a: u64, b: u64, m: u64) -> u64 {
    if m == 1 {
        return 0;
    }
    if a == 0 {
        return 1 - (b & 1);
    }
    if a == 1 || b == 0 {
        return 1;
    }
    if b == 1 || a.is_multiple_of(m) {
        return a % m;
    }
    // Every non-unit prime power component vanishes once the exponent reaches 64.
    let mut exp = 1;
    for _ in 1..b {
        exp = a.saturating_pow(exp as u32);
        if exp >= 64 {
            thread_local! {
                static CACHE: std::cell::RefCell<[(u64, u64); 256]> = const { std::cell::RefCell::new([(0, 0); 256]) };
            }
            let period = CACHE.with_borrow_mut(|cache| {
                let slot = &mut cache[(m.wrapping_mul(0x9e3779b97f4a7c15) >> 56) as usize];
                if slot.0 != m {
                    *slot = (m, carmichael_lambda(m));
                }
                slot.1
            });
            exp = mod_tetration(a, b - 1, period);
            // For prime m, a is a unit. For composite m, λ(m) ≤ φ(m) ≤ m - √m,
            // so lifting a small exponent by a period cannot overflow.
            if exp < 64 && period != m - 1 {
                exp += (64 - exp).div_ceil(period) * period;
            }
            break;
        }
    }
    mod_pow(a, exp, m)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_multiplicative_order() {
        for m in 1..=512 {
            let phi = (0..m).filter(|&a| gcd(a, m) == 1).count() as u64;
            let mut lambda = 1;
            for a in 0..m {
                let mut x = 1 % m;
                let order = (1..=m).find(|_| {
                    x = x * a % m;
                    x == 1 % m
                });
                assert_eq!(multiplicative_order(a, m), order);
                assert_eq!(is_primitive_root(a, m), order == Some(phi));
                if let Some(e) = order {
                    lambda = lcm(lambda, e);
                }
            }
            assert_eq!(carmichael_lambda(m), lambda);
        }
        assert_eq!(carmichael_lambda(1 << 63), 1 << 61);
        assert_eq!(carmichael_lambda(4_294_967_291), 4_294_967_290);
    }

    #[test]
    fn test_mod_tetration() {
        for m in (1..=256).chain([1 << 32, u64::MAX - 58, u64::MAX]) {
            for a in 0u64..=16 {
                let mut exp = 1u32;
                for b in 0..=5 {
                    let expected = if b == 0 {
                        1 % m
                    } else {
                        (0..exp).fold(1 % m, |v, _| (v as u128 * a as u128 % m as u128) as u64)
                    };
                    assert_eq!(mod_tetration(a, b, m), expected, "{a} {b} {m}");
                    if b > 0 {
                        let Some(next) = (a as u32).checked_pow(exp) else {
                            break;
                        };
                        if next > 100_000 {
                            break;
                        }
                        exp = next;
                    }
                }
            }
        }
        for a in 0..=32 {
            for m in 1..=4000 {
                let v = mod_tetration(a, u64::MAX - 1, m);
                if a < 2 {
                    assert_eq!(v, 1 % m);
                } else {
                    assert_eq!(mod_tetration(a, u64::MAX, m), v);
                }
            }
        }
    }
}
