use super::{Unsigned, montgomery_reduction64::MontgomeryReduction64};

/// Any x satisfying x^k = a modulo a prime p, with 0^0 = 1.
pub fn mod_kth_root(a: u64, mut k: u64, p: u64) -> Option<u64> {
    let a = a % p;
    if k == 0 {
        return (a == 1).then_some(1);
    }
    if a <= 1 {
        return Some(a);
    }
    let mont = MontgomeryReduction64::new(p);
    let one = p.wrapping_neg() % p;
    let convert = |a| (a as u128 * one as u128 % p as u128) as u64;
    let mul = |x, y| mont.mul::<false>(x, y);
    let pow = |mut x, mut e: u64| {
        let mut r = one;
        while e != 0 {
            if e & 1 != 0 {
                r = mul(r, x);
            }
            x = mul(x, x);
            e >>= 1;
        }
        r
    };
    let mut y = convert(a);
    let d = k.gcd(p - 1);
    let mut order = (p - 1) / d;
    if pow(y, order) != one {
        return None;
    }
    // Only prime powers shared with the image order require root extraction.
    let mut common = d.gcd(order);
    let mut q = 2;
    while common > 1 {
        if q * q > common {
            q = common;
        }
        if !common.is_multiple_of(q) {
            q += 1 + (q & 1);
            continue;
        }
        let mut power = 1;
        while k.is_multiple_of(q) {
            k /= q;
            power *= q;
        }
        while common.is_multiple_of(q) {
            common /= q;
        }
        order *= power;
        let mut s = (p - 1) / power;
        while s.is_multiple_of(q) {
            s /= q;
        }
        let mut remaining = (p - 1) / s / power;
        let u = if s == 1 { 1 } else { power.mod_inv(s) };
        let mut root = pow(y, u);
        let mut error = pow(y, power * u - 1);
        // Extract several q-adic digits at once while the correction fits a short scan.
        let mut radix = q;
        while radix <= 16 / q && radix < remaining {
            radix *= q;
        }
        let (mut unit, mut base) = (2..)
            .find_map(|v| {
                let g = pow(convert(v), s);
                let z = pow(g, (p - 1) / s / radix);
                (pow(z, radix / q) != one).then_some((g, z))
            })
            .unwrap();
        while error != one {
            if remaining < radix {
                base = pow(base, radix / remaining);
                radix = remaining;
            }
            remaining /= radix;
            let target = pow(error, remaining);
            let digit = correction(target, base, one, radix, mul);
            let factor = pow(unit, digit);
            root = mul(root, factor);
            if remaining == 1 {
                break;
            }
            error = mul(error, pow(factor, power));
            unit = pow(unit, radix);
        }
        y = root;
    }
    Some(mul(pow(y, k.mod_inv(order)), 1))
}

// Find j such that target * base^j = 1 in the subgroup of order q.
fn correction(mut target: u64, base: u64, one: u64, q: u64, mul: impl Fn(u64, u64) -> u64) -> u64 {
    if q <= 16 {
        let mut j = 0;
        while target != one {
            target = mul(target, base);
            j += 1;
        }
        return j;
    }
    let step = 1usize << (q.ilog2() / 2);
    let mask = 4 * step - 1;
    let mut table = vec![(0, 0); mask + 1];
    let mut stride = one;
    for j in 0..step {
        let mut i = stride as usize & mask;
        while table[i].0 != 0 {
            i = (i + 1) & mask;
        }
        table[i] = (stride, j);
        stride = mul(stride, base);
    }
    for offset in (0..).step_by(step) {
        let mut i = target as usize & mask;
        while table[i].0 != 0 {
            let (v, j) = table[i];
            if v == target {
                return (q + offset - j as u64) % q;
            }
            i = (i + 1) & mask;
        }
        target = mul(target, stride);
    }
    unreachable!()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        math::{PrimeList, mod_pow},
        tools::Xorshift,
    };

    #[test]
    fn test_mod_kth_root() {
        for p in PrimeList::new(317).primes().map(u64::from) {
            let mut powers = vec![1; p as usize];
            for k in 0..=p {
                let mut exists = vec![false; p as usize];
                for (x, value) in powers.iter_mut().enumerate() {
                    exists[*value as usize] = true;
                    *value = *value * x as u64 % p;
                }
                for a in 0..p {
                    let result = mod_kth_root(a, k, p);
                    assert_eq!(result.is_some(), exists[a as usize], "{a} {k} {p}");
                    if let Some(x) = result {
                        assert!(x < p);
                        assert_eq!((0..k).fold(1, |r, _| r * x % p), a);
                    }
                }
            }
        }
        let mut rng = Xorshift::default();
        for p in [
            257u64,
            487,
            10093,
            65537,
            998244353,
            18_446_744_069_414_584_321,
            u64::MAX - 58,
        ] {
            for k in [0, 1, 2, 3, 9, 27, 29, 128, 1 << 18, p - 1, p, u64::MAX] {
                for x in [0, 1, 2, p - 1]
                    .into_iter()
                    .chain(rng.random_iter(..p).take(100))
                {
                    let a = mod_pow(x, k, p);
                    let r = mod_kth_root(a, k, p).unwrap();
                    assert_eq!(mod_pow(r, k, p), a);
                }
            }
        }
    }
}
