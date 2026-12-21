use std::ops::Range;

/// $$\min(\{(a\times i+b)\bmod m\mid0\leq i<n\}\cup\{m\})$$
pub fn min_of_mod_of_linear(mut n: u64, mut a: u64, mut b: u64, mut m: u64) -> u64 {
    if n == 0 {
        return m;
    }
    if a >= m {
        a %= m;
    }
    if b >= m {
        b %= m;
    }
    let mut ans = 0u64;
    let mut pos = true;
    let mut p = 1;
    let mut q = 1;
    while a != 0 {
        let e = if pos { a } else { m } - 1;
        let r = m % a;
        let d = m - b;
        if if pos { b + 1 } else { d } > a {
            let t = (d - 1) / a + u64::from(pos);
            let c = (t - u64::from(pos)) * p + if pos { q } else { 0 };
            if n <= c {
                if !pos {
                    ans = ans.wrapping_sub(a.wrapping_mul((n - 1) / p));
                }
                break;
            }
            n -= c;
            if pos {
                b = a * t - d;
            } else {
                b += a * t;
            }
        }
        if r != 0 {
            let x = m / a * p + q;
            q = x;
            p = x - p;
        }
        if pos {
            ans = ans.wrapping_add(e);
        } else {
            ans = ans.wrapping_sub(e);
        }
        m = a;
        a = r;
        b = e - b;
        pos = !pos;
    }
    if pos {
        ans.wrapping_add(b)
    } else {
        ans.wrapping_sub(b)
    }
}

/// Least x >= 0 with (ax+b) mod m in the given subrange of 0..m.
pub fn first_mod_range_of_linear(mut a: u64, b: u64, mut m: u64, range: Range<u64>) -> Option<u64> {
    if range.is_empty() {
        return None;
    }
    let b = b % m;
    if range.contains(&b) {
        return Some(0);
    }
    let width = range.end - range.start;
    let mut right = if b < range.start {
        range.end - b - 1
    } else {
        m - (b - range.end) - 1
    };
    a %= m;
    // The original index is offset + p*x + q*floor(a*x/m).
    let (mut offset, mut p, mut q) = (0, 1, 0);
    while a != 0 {
        let k = right / a;
        let rem = right % a;
        if rem < width {
            return Some(offset + p * ((right - width) / a + 1));
        }
        offset += p * (k + 1);
        right = a - rem + width - 1;
        (p, q) = (p * (m / a) + q, p);
        (m, a) = (a, m % a);
    }
    None
}

/// Strict prefix minima of (ax+b) mod m. Starting at x=0, each (end, step)
/// advances x by step repeatedly up to and including end.
pub fn min_of_mod_of_linear_segments(a: u64, b: u64, m: u64) -> impl Iterator<Item = (u64, u64)> {
    let (mut x, mut y) = (0, b % m);
    let mut up = a % m;
    let mut down = m - up;
    // Adjacent lattice vectors (p,-down), (q,up) have determinant m.
    let (mut p, mut q) = (1, 1);
    std::iter::from_fn(move || {
        while down > y {
            q += p * (up / down);
            up %= down;
            if up == 0 {
                return None;
            }
            let k = (down - y - 1) / up;
            down -= k * up;
            p += k * q;
            if down > up {
                down -= up;
                p += q;
            }
        }
        x += p * (y / down);
        y %= down;
        Some((x, p))
    })
}

/// Strict prefix maxima, encoded like min_of_mod_of_linear_segments.
pub fn max_of_mod_of_linear_segments(a: u64, b: u64, m: u64) -> impl Iterator<Item = (u64, u64)> {
    min_of_mod_of_linear_segments(m - a % m, m - 1 - b % m, m)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::{Xorshift, testutil::integer_cases};

    #[test]
    fn test_min_of_mod_of_linear() {
        for m in integer_cases(1..=u64::MAX) {
            for n in 0..=16u64 {
                let a = m / n.max(1);
                let b = m - a * n;
                let expected = (0..n)
                    .map(|i| (u128::from(i) * u128::from(a) + u128::from(b)) % u128::from(m))
                    .min()
                    .unwrap_or(u128::from(m));
                assert_eq!(u128::from(min_of_mod_of_linear(n, a, b, m)), expected);
            }
        }
        const A: u64 = 1_000;
        const Q: usize = 1_000;
        let mut rng = Xorshift::default();
        for _ in 0..Q {
            let (n, a, b, m) = rng.random((..A, ..A, ..A, 1..A));
            let expected = (0..n).map(|i| (a * i + b) % m).min().unwrap_or(m);
            assert_eq!(min_of_mod_of_linear(n, a, b, m), expected);
        }
    }

    #[test]
    fn test_first_mod_range_of_linear() {
        for m in 1..=30 {
            for a in 0..m {
                for b in 0..m {
                    for l in 0..=m {
                        for r in l..=m {
                            let want = (0..m).find(|&x| (l..r).contains(&((a * x + b) % m)));
                            assert_eq!(first_mod_range_of_linear(a, b, m, l..r), want);
                        }
                    }
                }
            }
        }
        let m = u64::MAX;
        assert_eq!(first_mod_range_of_linear(1, m, m, m - 1..m), Some(m - 1));
        assert_eq!(
            first_mod_range_of_linear(m - 1, m - 2, m, m - 1..m),
            Some(m - 1)
        );
    }

    #[test]
    fn test_mod_of_linear_segments() {
        for m in 1..=96 {
            for a in 0..m {
                for b in 0..m {
                    let mut lo = b;
                    let mut hi = b;
                    let mut mins = vec![];
                    let mut maxs = vec![];
                    for x in 1..m {
                        let v = (a * x + b) % m;
                        if v < lo {
                            mins.push(x);
                            lo = v;
                        }
                        if v > hi {
                            maxs.push(x);
                            hi = v;
                        }
                    }
                    for (segments, expected) in [
                        (
                            min_of_mod_of_linear_segments(a, b, m).collect::<Vec<_>>(),
                            mins,
                        ),
                        (max_of_mod_of_linear_segments(a, b, m).collect(), maxs),
                    ] {
                        let mut prev = 0;
                        let mut it = expected.into_iter();
                        for (end, step) in segments {
                            assert!(end > prev && step > 0);
                            while prev < end {
                                prev += step;
                                assert_eq!(Some(prev), it.next());
                            }
                            assert_eq!(prev, end);
                        }
                        assert_eq!(it.next(), None);
                    }
                }
            }
        }
        let m = u64::MAX;
        assert!(min_of_mod_of_linear_segments(m - 1, m - 1, m).eq([(m - 1, 1)]));
        assert!(max_of_mod_of_linear_segments(m - 1, 0, m).eq([(1, 1)]));
    }
}
