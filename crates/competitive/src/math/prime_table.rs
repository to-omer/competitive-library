use super::{One, Zero};
use std::{iter::once, ops::Mul};

#[derive(Clone, Debug)]
pub struct PrimeTable {
    max_n: u32,
    table: Vec<u32>,
}

impl PrimeTable {
    pub fn new(max_n: u32) -> Self {
        let mut table = vec![1; (max_n as usize).div_ceil(2)];
        table[0] = 0;
        for i in (3..).step_by(2) {
            let i2 = i * i;
            if i2 > max_n {
                break;
            }
            if table[i as usize >> 1] == 1 {
                for j in (i2..=max_n).step_by(i as usize * 2) {
                    if table[j as usize >> 1] == 1 {
                        table[j as usize >> 1] = i;
                    }
                }
            }
        }
        PrimeTable { max_n, table }
    }
    pub fn is_prime(&self, n: u32) -> bool {
        n == 2 || n % 2 == 1 && self.table[n as usize >> 1] == 1
    }
    pub fn primes(&self) -> impl Iterator<Item = u32> + '_ {
        once(2).chain(self.table.iter().enumerate().filter_map(|(i, b)| {
            if *b == 1 {
                Some(i as u32 * 2 + 1)
            } else {
                None
            }
        }))
    }
    pub fn trial_division<F>(&self, mut n: u32, mut f: F)
    where
        F: FnMut(u32, u32),
    {
        let k = n.trailing_zeros();
        if k > 0 {
            f(2, k);
        }
        n >>= k;
        while self.table[n as usize >> 1] > 1 {
            let p = self.table[n as usize >> 1];
            let mut cnt = 1;
            n /= p;
            while self.table[n as usize >> 1] == p {
                n /= p;
                cnt += 1;
            }
            if n == p {
                cnt += 1;
                n /= p;
            }
            f(p, cnt);
        }
        if n > 1 {
            f(n, 1);
        }
    }
    pub fn prime_factors(&self, n: u32) -> Vec<(u32, u32)> {
        let mut factors = vec![];
        self.trial_division(n, |p, c| factors.push((p, c)));
        factors
    }
    pub fn count_divisors(&self, n: u32) -> u32 {
        let mut divisor_cnt = 1;
        self.trial_division(n, |_, cnt| divisor_cnt *= cnt + 1);
        divisor_cnt
    }
    pub fn divisors(&self, n: u32) -> Vec<u32> {
        let mut d = vec![1u32];
        self.trial_division(n, |p, c| {
            let k = d.len();
            let mut acc = 1;
            for _ in 0..c {
                acc *= p;
                for i in 0..k {
                    d.push(d[i] * acc);
                }
            }
        });
        d.sort_unstable();
        d
    }
    /// Values at 0..=max_n with zero at 0. The callback returns f(p^c).
    pub fn multiplicative_table<T>(&self, mut prime_power: impl FnMut(u32, u32) -> T) -> Vec<T>
    where
        T: Copy + Zero + One + Mul<Output = T>,
    {
        let n = self.max_n as usize;
        let mut values = vec![T::zero(); n + 1];
        if n == 0 {
            return values;
        }
        values[1] = T::one();
        let least = |i: usize| match self.table[i >> 1] {
            1 => i as u32,
            p => p,
        };
        // For odd i, the part coprime to its least prime factor.
        let mut rest = vec![0u32; self.table.len()];
        for i in (3..=n).step_by(2) {
            let p = least(i);
            let j = i / p as usize;
            if least(j) != p {
                rest[i >> 1] = j as u32;
                values[i] = if j == 1 {
                    prime_power(p, 1)
                } else {
                    values[j] * values[p as usize]
                };
            } else {
                let r = rest[j >> 1];
                rest[i >> 1] = r;
                values[i] = if r == 1 {
                    prime_power(p, (i as u32).ilog(p))
                } else {
                    values[r as usize] * values[i / r as usize]
                };
            }
        }
        let twos: Vec<_> = (1..=n.ilog2()).map(|c| prime_power(2, c)).collect();
        for i in (2..=n).step_by(2) {
            let c = i.trailing_zeros();
            values[i] = twos[c as usize - 1] * values[i >> c];
        }
        values
    }
    pub fn euler_phi_table(&self) -> Vec<u32> {
        self.multiplicative_table(|p, c| p.pow(c - 1) * (p - 1))
    }
    pub fn moebius_table(&self) -> Vec<i8> {
        self.multiplicative_table(|_, c| if c == 1 { -1 } else { 0 })
    }
    pub fn divisor_count_table(&self) -> Vec<u32> {
        self.multiplicative_table(|_, c| c + 1)
    }
    pub fn divisor_sum_table(&self) -> Vec<u64> {
        self.multiplicative_table(|p, c| (0..c).fold(1, |s, _| s * p as u64 + 1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::Xorshift;

    pub fn divisors(n: u32) -> Vec<u32> {
        let mut res = vec![];
        for i in 1..(n as f32).sqrt() as u32 + 1 {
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
    fn test_prime_table() {
        for n in (1..=30).chain([1000, 10_000]) {
            let primes = PrimeTable::new(n);
            for x in 1..=n {
                let is_prime = x >= 2 && (2..).take_while(|&d| d * d <= x).all(|d| x % d != 0);
                assert_eq!(primes.is_prime(x), is_prime);
                let factors = primes.prime_factors(x);
                assert_eq!(factors.iter().map(|&(p, e)| p.pow(e)).product::<u32>(), x);
                assert!(factors.windows(2).all(|w| w[0].0 < w[1].0));
                for &(p, e) in &factors {
                    assert!(p >= 2 && e > 0);
                    assert!((2..).take_while(|&d| d * d <= p).all(|d| p % d != 0));
                }
                assert_eq!(
                    primes.count_divisors(x),
                    (1..=x).filter(|d| x % d == 0).count() as u32
                );
            }
        }
    }

    #[test]
    fn test_divisors() {
        let mut rng = Xorshift::default();
        let pt = PrimeTable::new(200001);
        for n in (1..1000).chain(rng.random_iter(1..=200000).take(100)) {
            assert_eq!(pt.divisors(n), divisors(n));
        }
    }

    #[test]
    fn test_multiplicative_tables() {
        for n in [1, 2, 3, 4, 5121] {
            let pt = PrimeTable::new(n);
            let phi = pt.euler_phi_table();
            let mu = pt.moebius_table();
            let tau = pt.divisor_count_table();
            let sigma = pt.divisor_sum_table();
            for table_len in [phi.len(), mu.len(), tau.len(), sigma.len()] {
                assert_eq!(table_len, n as usize + 1);
            }
            assert_eq!((phi[0], mu[0], tau[0], sigma[0]), (0, 0, 0, 0));
            for i in 1..=n {
                let divisors: Vec<_> = (1..=i).filter(|d| i % d == 0).collect();
                let sum: i8 = divisors[..divisors.len() - 1]
                    .iter()
                    .map(|&d| mu[d as usize])
                    .sum();
                assert_eq!(mu[i as usize], i8::from(i == 1) - sum);
                let coprime = (1..=i)
                    .filter(|&j| crate::math::gcd(j as u64, i as u64) == 1)
                    .count();
                assert_eq!(phi[i as usize] as usize, coprime);
                assert_eq!(tau[i as usize] as usize, divisors.len());
                assert_eq!(
                    sigma[i as usize],
                    divisors.iter().map(|&d| d as u64).sum::<u64>()
                );
            }
        }
    }
}
