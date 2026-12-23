use super::gcd;

/// Primitive triples (odd leg, even leg, hypotenuse) with hypotenuse at most limit.
pub fn primitive_pythagorean_triples(limit: u64) -> impl Iterator<Item = (u64, u64, u64)> {
    (2..=limit.isqrt()).flat_map(move |m| {
        let square = m * m;
        let end = (limit - square).isqrt().min(m - 1);
        (1 + m % 2..=end)
            .step_by(2)
            .filter(move |&n| gcd(m, n) == 1)
            .map(move |n| (square - n * n, 2 * m * n, square + n * n))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_primitive_pythagorean_triples() {
        for n in [0u64, 1, 4, 5, 12, 13, 25, 4096] {
            let mut expected = Vec::new();
            for a in (1..n).step_by(2) {
                for b in (2..n).step_by(2) {
                    let c = (a * a + b * b).isqrt();
                    if c <= n && c * c == a * a + b * b && gcd(a, b) == 1 {
                        expected.push((a, b, c));
                    }
                }
            }
            let mut found: Vec<_> = primitive_pythagorean_triples(n).collect();
            found.sort_unstable();
            assert_eq!(found, expected);
        }
    }
}
