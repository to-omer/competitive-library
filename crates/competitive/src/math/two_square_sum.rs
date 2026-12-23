use super::{Complex, mod_pow, prime_factors, prime_factors_flatten, prime_factors_flatten_batch};

/// All ordered nonnegative pairs (x, y) with x² + y² = n.
pub fn two_square_sum(n: u64) -> Vec<(u32, u32)> {
    representations(n, &prime_factors_flatten(n))
}

/// Enumerates all ordered nonnegative representations in input order.
pub fn two_square_sum_batch(
    values: impl IntoIterator<Item = u64>,
) -> impl Iterator<Item = Vec<(u32, u32)>> {
    let values: Vec<_> = values.into_iter().collect();
    let factors = prime_factors_flatten_batch(values.iter().copied());
    let mut cache = std::collections::HashMap::new();
    for (i, &n) in values.iter().enumerate() {
        cache.insert(n, (i, None));
    }
    values
        .into_iter()
        .zip(factors)
        .enumerate()
        .map(move |(i, (n, f))| {
            let (last, pairs) = cache.get_mut(&n).unwrap();
            let pairs = pairs.get_or_insert_with(|| representations(n, &f));
            if *last == i {
                std::mem::take(pairs)
            } else {
                pairs.clone()
            }
        })
}

impl Complex<i64> {
    /// Returns the unit and prime powers of a nonzero Gaussian integer with norm fitting in u64.
    pub fn gaussian_prime_factors(mut self) -> (Self, Vec<(Self, u32)>) {
        let norm = u64::try_from(self.map(i128::from).norm()).unwrap();
        assert_ne!(norm, 0);
        let mut factors = Vec::new();
        for (p, e) in prime_factors(norm) {
            if p % 4 == 3 {
                let q = Self::new(p as i64, 0);
                factors.push((q, e / 2));
                self /= (p as i64).pow(e / 2);
                continue;
            }
            let z = split_prime(p);
            for factor in [z, z.conjugate()] {
                let mut count = 0;
                loop {
                    let w = self.map(i128::from) * factor.conjugate().map(i128::from);
                    if w.re % p as i128 != 0 || w.im % p as i128 != 0 {
                        break;
                    }
                    self = w.map(|v| (v / p as i128) as i64);
                    count += 1;
                }
                if count != 0 {
                    factors.push((factor, count));
                }
            }
        }
        (self, factors)
    }
}

fn split_prime(p: u64) -> Complex<i64> {
    if p == 2 {
        return Complex::new(1, 1);
    }
    let mut a = p;
    let mut b = (2..)
        .map(|x| mod_pow(x, (p - 1) / 4, p))
        .find(|&r| r != 1 && r != p - 1)
        .unwrap();
    while b as u128 * b as u128 > p as u128 {
        (a, b) = (b, a % b);
    }
    Complex::new(b as i64, (p - b * b).isqrt() as i64)
}

fn representations(n: u64, factors: &[u64]) -> Vec<(u32, u32)> {
    if n == 0 {
        return vec![(0, 0)];
    }
    let mut common = Complex::new(1, 0);
    let mut len = 1;
    for group in factors.chunk_by(|a, b| a == b) {
        let p = group[0];
        if p % 4 == 1 {
            len *= group.len() + 1;
        } else {
            if group.len() % 2 == 1 {
                if p != 2 {
                    return Vec::new();
                }
                common = Complex::new(1, 1) * common;
            }
            common *= (p as i64).pow((group.len() / 2) as u32);
        }
    }
    let mut paired = false;
    let mut products = Vec::with_capacity(len.div_ceil(2));
    products.push(common);
    for group in factors.chunk_by(|a, b| a == b) {
        let p = group[0];
        if p % 4 != 1 {
            continue;
        }
        let z = split_prime(p);
        let base = products.len();
        // Complementary choices of exponents give conjugates up to a unit.
        // After the first odd exponent, exactly one of each pair is present.
        let half = group.len() % 2 != 0 && !paired;
        let last = if half { group.len() / 2 } else { group.len() };
        let mut power = Complex::new(1, 0);
        for _ in last..group.len() {
            power *= z.conjugate();
        }
        for _ in 0..last {
            for j in products.len() - base..products.len() {
                products.push(products[j] * z);
            }
            let end = products.len() - base;
            for x in &mut products[..end] {
                *x *= z.conjugate();
            }
        }
        if half {
            for x in &mut products {
                *x *= power;
            }
            paired = true;
        }
    }
    let mut result = Vec::with_capacity(len + 1);
    let take = if paired {
        products.len()
    } else {
        products.len().div_ceil(2)
    };
    for Complex { re, im } in products.into_iter().take(take) {
        let (x, y) = (re.unsigned_abs() as u32, im.unsigned_abs() as u32);
        result.push((x, y));
        if x != y {
            result.push((y, x));
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{math::is_prime, tools::Xorshift};

    #[test]
    fn test_gaussian_prime_factors() {
        let mut rng = Xorshift::default();
        let max = 1_000_000_000i64;
        for (a, b) in (-100..=100)
            .flat_map(|x| (-100..=100).map(move |y| (x, y)))
            .chain([(max, max), (-max, 1), (0, max), (u32::MAX as i64, 0)])
            .chain(rng.random_iter((-max..=max, -max..=max)).take(20000))
        {
            if a == 0 && b == 0 {
                continue;
            }
            let z = Complex::new(a, b);
            let (mut unit, factors) = z.gaussian_prime_factors();
            assert_eq!(unit.norm(), 1);
            for (i, &(q, e)) in factors.iter().enumerate() {
                assert!(e > 0 && factors[..i].iter().all(|&(v, _)| v != q));
                if q.im == 0 {
                    assert!(is_prime(q.re as u64) && q.re % 4 == 3);
                } else {
                    assert!(is_prime(q.map(i128::from).norm() as u64));
                }
                for _ in 0..e {
                    unit *= q;
                }
            }
            assert_eq!(unit, z);
        }
    }

    #[test]
    fn test_two_square_sum() {
        let n = 100000usize;
        let mut expected = vec![Vec::new(); n + 1];
        for x in 0..=n.isqrt() {
            for y in 0..=(n - x * x).isqrt() {
                expected[x * x + y * y].push((x as u32, y as u32));
            }
        }
        let values = (0..=n as u64).chain([0, 0, 1, 1, 65, 65, 325, 65]);
        for (x, batch) in values.clone().zip(two_square_sum_batch(values)) {
            let mut single = two_square_sum(x);
            assert_eq!(single, batch);
            single.sort_unstable();
            assert_eq!(single, expected[x as usize], "{x}");
        }
        let m = u32::MAX as u64;
        for x in [m * m, m * m + 1, u64::MAX - 1, u64::MAX] {
            let pairs = two_square_sum(x);
            if x <= m * m + 1 {
                assert!(pairs.contains(&(m as u32, (x - m * m) as u32)));
            }
            for (a, b) in pairs {
                assert_eq!((a as u128).pow(2) + (b as u128).pow(2), x as u128);
            }
        }
    }
}
