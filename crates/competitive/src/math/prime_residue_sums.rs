use super::{AdditiveOperation, ArrayOperation, DirichletPrefixSums};
use std::num::Wrapping;

impl<const M: usize> DirichletPrefixSums<[(u64, u128); M]> {
    /// Prime counts and exact sums indexed by residue modulo M (4 or 6).
    pub fn prime_residue_sums(n: u64) -> Self {
        assert!(M == 4 || M == 6);
        let m = M as u128;
        let sums = DirichletPrefixSums::from_fn(n, |x| {
            let x = u128::from(x);
            let progression = |r| {
                let count = (x + m - r) / m;
                let sum = count * (r + (m / 2) * count) - count * (m / 2);
                (Wrapping(count), Wrapping(sum))
            };
            let (a, b) = progression(1);
            let (c, d) = progression(m - 1);
            [a, b, c, d]
        })
        .prime_prefix_sums::<ArrayOperation<AdditiveOperation<_>, 4>>(
            |[a, b, c, d], [e, f, g, h]| {
                // The units are 1 and -1. Multiplication by -1 exchanges the two classes.
                [a * e + c * g, b * f + d * h, a * g + c * e, b * h + d * f]
            },
        );
        Self::from_fn(n, |q| {
            let [a, b, c, d] = sums[q];
            let mut result = [(0, 0); M];
            result[1] = (a.0 as u64, b.0);
            result[M - 1] = (c.0 as u64, d.0);
            if q >= 2 {
                result[2] = (1, 2);
            }
            if M == 6 && q >= 3 {
                result[3] = (1, 3);
            }
            result
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::PrimeTable;

    #[test]
    fn residue_sums() {
        fn check<const M: usize>() {
            let table = PrimeTable::new(1_000_001);
            for k in (1..=32).chain([63, 64, 99, 100]) {
                for n in (k * k * k - 1).max(1)..=k * k * k + 1 {
                    let sums = DirichletPrefixSums::<[_; M]>::prime_residue_sums(n);
                    let mut primes = table.primes().map(u64::from).peekable();
                    let mut expected = [(0, 0); M];
                    for q in DirichletPrefixSums::<u64>::quotients(n) {
                        while let Some(p) = primes.next_if(|&p| p <= q) {
                            let (count, sum) = &mut expected[p as usize % M];
                            *count += 1;
                            *sum += u128::from(p);
                        }
                        assert_eq!(sums[q], expected);
                    }
                }
            }
        }
        check::<4>();
        check::<6>();
    }
}
