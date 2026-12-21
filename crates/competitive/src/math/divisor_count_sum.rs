/// Sum of the numbers of positive divisors of 1..=n.
pub fn divisor_count_sum(n: u64) -> u128 {
    if n < 1 << 17 {
        // Between consecutive squares the root is at least 1/726 from
        // the next integer. All integer inputs here are exact in f64.
        let n = n as u32;
        let root = (n as f64).sqrt() as u32;
        let tail: u32 = (2..=root).map(|i| n / i).sum();
        return (2 * (n + tail) - root * root) as u128;
    }
    if n <= u64::MAX - (1 << 33) {
        sum_large::<0>(n)
    } else {
        sum_large::<2>(n)
    }
}

fn sum_large<const OFFSET: u64>(n: u64) -> u128 {
    let root = n.isqrt();
    let cutoff = 6 << (n.ilog2() / 3);
    let mut x = root;
    let mut sum = 0u128;
    // h = y + OFFSET is just above n/x. A candidate (c,d) with failed
    // Farey neighbor (a,b), ad-bc=1, has h+d <= n/(x-c)+1. The vertical
    // sentinel can reach n/x+2, so reserve 2*root or shift the comparison.
    let mut y = n / x + 1 - OFFSET;
    let above = |x: u64, y: u64| x * y > n - OFFSET * x;
    let mut stack = vec![(0, 1), (1, 1)];
    let (mut a, mut b) = (1, 0);
    while x > cutoff {
        let (mut c, mut d);
        loop {
            (c, d) = stack.pop().unwrap();
            if above(x - c, y + d) {
                break;
            }
            (a, b) = (c, d);
        }
        while a + c < x {
            let t = x - a - c;
            if above(t, y + b + d) {
                stack.push((c, d));
                c += a;
                d += b;
            } else if t * d <= (y + b + d + OFFSET) * c {
                // The failed point is below n/t, so n/t² >= d/c.
                break;
            } else {
                a += c;
                b += d;
            }
        }
        // For an accepted mediant, n*c*(c-a)/(x*(x-a)*(x-c)) < 1/a
        // implies c*(c-1)<x, so even c*(h+d) fits in u64.
        loop {
            sum += (c * (y + OFFSET - 1) + (c - 1) * (d + 1) / 2) as u128;
            x -= c;
            y += d;
            if !above(x - c, y + d) {
                break;
            }
        }
        (a, b) = (c, d);
    }
    for i in 1..=x {
        sum += (n / i) as u128;
    }
    2 * sum - (root * root) as u128
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_divisor_count_sum() {
        let mut counts = vec![0; (1 << 17) + 2];
        for d in 1..counts.len() {
            for n in (d..counts.len()).step_by(d) {
                counts[n] += 1;
            }
        }
        let mut total = 0;
        for (n, c) in counts.into_iter().enumerate() {
            total += c;
            assert_eq!(divisor_count_sum(n as u64), total);
        }
        for k in 12..=22 {
            for n in [(1u64 << (2 * k)) - 1, 1 << (2 * k), (1 << (2 * k)) + 1] {
                let r = n.isqrt();
                let half: u128 = (1..=r).map(|i| u128::from(n / i)).sum();
                assert_eq!(divisor_count_sum(n), 2 * half - u128::from(r * r));
            }
        }
        // Computed independently by summing n/i through floor(sqrt(n)).
        assert_eq!(divisor_count_sum(u64::MAX), 821_172_508_510_810_019_729);
    }
}
