use super::PrimeList;

/// Number of positive square-free integers at most n.
pub fn count_squarefrees(n: u64) -> u64 {
    if n == 0 {
        return 0;
    }
    let fourth = n.isqrt().isqrt() as u32;
    let cutoff = fourth.max((0.11 * (n as f64).powf(0.4)) as u32);
    let limit = (cutoff * 13).min(n.isqrt() as u32);
    let index = |d: u32| (n / (d as u64 + 1).pow(2)) as usize;
    let b = index(cutoff);
    let k = index(limit);
    let mut small = vec![0i32; rank(cutoff) + 1];
    let mut large = vec![0i32; b + 1];
    // On integers coprime to 2310 the default μ is -1. Only composites and 1
    // need corrections. A composite up to 13 * cutoff has no larger prime factor.
    let mut primes = Vec::with_capacity((cutoff / 10) as usize);
    let mut bits = vec![!0u64; rank(cutoff).div_ceil(64)];
    for p in PrimeList::new(cutoff.isqrt()).primes().skip(5) {
        let end = cutoff / p;
        for block in (0..=end).step_by(2310) {
            for &r in &RESIDUES {
                let d = block + r as u32;
                if d > end {
                    break;
                }
                if d < p {
                    continue;
                }
                let j = rank(d * p) - 1;
                bits[j / 64] &= !(1 << (j % 64));
            }
        }
    }
    bits[0] &= !1;
    for (i, mut word) in bits.into_iter().enumerate() {
        while word != 0 {
            let j = i * 64 + word.trailing_zeros() as usize;
            word &= word - 1;
            let p = (j / 480 * 2310) as u32 + RESIDUES[j % 480] as u32;
            if p > cutoff {
                break;
            }
            let square = p as u64 * p as u64;
            let shift = square.ilog2();
            let inverse = ((1u128 << (64 + shift)) / square as u128 + 1) as u64;
            primes.push((p, shift, inverse));
        }
    }
    small[1] = 2;
    Sieve {
        n,
        cutoff,
        limit,
        small: &mut small,
        large: &mut large,
    }
    .enumerate(&primes, 1, 1);

    let mut answer = 0u64;
    let mut divisors = Vec::new();
    let mut j = 0;
    for block in (0..=cutoff).step_by(2310) {
        for &r in &RESIDUES {
            let d = block + r as u32;
            if d > cutoff {
                break;
            }
            j += 1;
            let mu = small[j] - 1;
            small[j] = small[j - 1] + mu;
            let count = sifted(n / (d as u64 * d as u64));
            answer = answer.wrapping_add(count.wrapping_mul(mu as u64));
            if d > 1 && d <= fourth {
                divisors.push((d, mu, u64::MAX / (2310 * d as u64) + 1));
            }
        }
    }
    // Each bucket holds at most 2 * limit corrections, below bit 30 even at u64::MAX.
    const SKIP: i32 = 1 << 30;
    for s in [4, 9, 25, 49, 121] {
        for i in (s..=b).step_by(s) {
            large[i] |= SKIP;
        }
    }
    let prefix = small[j];
    let mut corrections = prefix + j as i32;
    for i in (1..=b).rev() {
        corrections += large[i] & (SKIP - 1);
        if large[i] >= SKIP {
            continue;
        }
        // Bias above the exact root by less than one, including conversion error.
        let x = ((n as f64 * (1.0 + 1e-14) / i as f64).sqrt()) as u64;
        let x = (x - u64::from(x as u128 * x as u128 * i as u128 > n as u128)) as u32;
        let mut sum = corrections - rank(x) as i32;
        if i <= k {
            // Hyperbola split of sum_{d*t <= x} μ(d) = 1 on the same coprime set.
            let split = rank((x as f64).sqrt() as u32);
            let mut acc = 1 - rank(x) as i32 + split as i32 * small[split];
            for &(d, mu, inv) in &divisors[..split - 1] {
                // z encodes x / (2310*d). Its error is below 2^-32, smaller
                // than the gap 1/(2310*d) between possible fractions.
                let z = x as u128 * inv as u128;
                let residue = ((z as u64 as u128 * 2310) >> 64) as usize;
                let r = (z >> 64) as usize * 480 + PREFIX[residue] as usize;
                let value = if r <= j {
                    small[r]
                } else {
                    large[i * d as usize * d as usize]
                };
                acc = acc.wrapping_sub(mu * r as i32 + value);
            }
            sum = acc;
        }
        large[i] = sum;
        answer = answer.wrapping_add_signed((sum - prefix) as i64);
    }
    answer
}

const RESIDUES: [u16; 480] = {
    let mut a = [0; 480];
    let mut x = 1;
    let mut i = 0;
    while x < 2310 {
        if x % 3 != 0 && x % 5 != 0 && x % 7 != 0 && x % 11 != 0 {
            a[i] = x;
            i += 1;
        }
        x += 2;
    }
    a
};

static PREFIX: [u16; 2310] = {
    let mut a = [0; 2310];
    let mut i = 1;
    let mut j = 0;
    while i < 2310 {
        if i == RESIDUES[j] as usize {
            j += 1;
        }
        a[i] = j as u16;
        i += 1;
    }
    a
};

fn rank(x: u32) -> usize {
    (x / 2310 * 480) as usize + PREFIX[(x % 2310) as usize] as usize
}

fn sifted(x: u64) -> u64 {
    static PREFIX: [u16; 44100] = {
        let mut a = [0; 44100];
        let mut i = 1;
        while i < a.len() {
            a[i] = a[i - 1] + (i % 4 != 0 && i % 9 != 0 && i % 25 != 0 && i % 49 != 0) as u16;
            i += 1;
        }
        a
    };
    let count = |v: u64| v / 44100 * 27648 + PREFIX[(v % 44100) as usize] as u64;
    count(x) - count(x / 121)
}

struct Sieve<'a> {
    n: u64,
    cutoff: u32,
    limit: u32,
    small: &'a mut [i32],
    large: &'a mut [i32],
}

impl Sieve<'_> {
    fn enumerate(&mut self, mut primes: &[(u32, u32, u64)], x: u32, mu: i32) {
        let bound = self.limit / x;
        while let Some(&(p, _, _)) = primes.first() {
            if p as u64 * p as u64 > bound as u64 {
                break;
            }
            primes = &primes[1..];
            let mut y = x * p;
            let mut sign = -mu;
            loop {
                if y <= self.cutoff {
                    self.small[rank(y)] += sign + 1;
                } else {
                    self.large[(self.n / (y as u64 * y as u64)) as usize] += sign + 1;
                }
                self.enumerate(primes, y, sign);
                if y as u64 * p as u64 > self.limit as u64 {
                    break;
                }
                y *= p;
                sign = 0;
            }
        }
        if mu == 1 {
            return;
        }
        let low = self.cutoff / x;
        while let Some(&(p, _, _)) = primes.first() {
            if p > low {
                break;
            }
            self.small[rank(x * p)] += 1 - mu;
            primes = &primes[1..];
        }
        // Here x >= 13, so the rounded-up reciprocal contributes less than 1/p².
        let a = self.n / (x as u64 * x as u64);
        for &(p, shift, inverse) in primes {
            if p > bound {
                break;
            }
            let i = (((a as u128 * inverse as u128) >> 64) as u64 >> shift) as usize;
            self.large[i] += 1 - mu;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_count_squarefrees() {
        let n = 2_000_000;
        let mut free = vec![true; n + 1];
        for d in 2..=n.isqrt() {
            for i in (d * d..=n).step_by(d * d) {
                free[i] = false;
            }
        }
        let mut count = 0;
        for (i, &ok) in free.iter().enumerate() {
            count += u64::from(i > 0 && ok);
            if i < 1000 || i.abs_diff(i.isqrt().pow(2)) <= 1 || (i + 1).isqrt().pow(2) == i + 1 {
                assert_eq!(count_squarefrees(i as u64), count, "{i}");
            }
        }
        assert_eq!(
            count_squarefrees(999_999_999_999_999_987),
            607_927_101_854_022_743
        );
        let m = u64::MAX;
        assert_eq!(count_squarefrees(m), count_squarefrees(m - 1) + 1);
    }
}
