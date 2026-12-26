use super::{DirichletPrefixSums, SbtNode, URational, rational_binary_search};

/// Reduced fractions in [0, 1] with denominator at most a positive order.
#[derive(Debug, Clone)]
pub struct FareySequence {
    order: u32,
    terms: Vec<(u64, i64)>,
    last: u64,
}

impl FareySequence {
    pub fn new(order: u32) -> Self {
        let n = u64::from(order);
        let sums = DirichletPrefixSums::mertens(n);
        let mut prev = 0;
        let mut last = 0;
        let mut terms = Vec::new();
        for (q, &sum) in DirichletPrefixSums::<i128>::quotients(n)
            .rev()
            .zip(sums.as_slice())
        {
            // All d in this block have floor(n / d) = q.
            let weight = sum - prev;
            if weight != 0 {
                last += weight * i128::from(q * (q + 1) / 2);
                terms.push((q, weight as i64));
            }
            prev = sum;
        }
        Self {
            order,
            terms,
            last: last as u64,
        }
    }

    /// Counts the fractions at most `x`.
    pub fn count_le(&self, x: URational<u64>) -> u64 {
        if x.num >= x.den {
            return self.last + 1;
        }
        // The lower bound has the same rank and a denominator that fits in u32.
        let x = if x.den > u64::from(u32::MAX) {
            SbtNode::approximate(x, u64::from(self.order)).l
        } else {
            x
        };
        if x.num == 0 {
            return 1;
        }
        let (mut a, mut b) = (x.num, x.den);
        let first = b.div_ceil(a);
        let terms = self.terms.iter().take_while(|&&(q, _)| q >= first);
        // Every second Euclidean step at least halves b. Rounding a/b up
        // to 64 fractional bits preserves floor(q*a/b) since q*b < 2^64.
        let mut steps = [(0, 0); 2 * u32::BITS as usize];
        let mut len = 0;
        while a != 0 {
            let slope = (u128::from(a) << 64).div_ceil(u128::from(b)) as u64;
            steps[len] = (slope, b / a);
            len += 1;
            (a, b) = (b % a, a);
        }
        terms.fold(1u64, |sum, &(mut q, weight)| {
            // Transposing the q by t rectangle alternates between counting
            // points on or below the line and strictly below it.
            let mut value = 0u64;
            let mut strict = false;
            for &(slope, k) in &steps[..len] {
                let t = ((u128::from(q) * u128::from(slope)) >> 64) as u64;
                // k*t <= q and t < q, so both products fit in u64.
                let area = q * t - k * t * (t + 1) / 2;
                value = if strict {
                    value.wrapping_sub(area)
                } else {
                    value.wrapping_add(area)
                };
                strict = !strict;
                q = t;
                if q == 0 {
                    break;
                }
            }
            if strict {
                value = value.wrapping_add(q);
            }
            sum.wrapping_add(value.wrapping_mul(weight as u64))
        })
    }

    /// Returns the zero-based k-th fraction, starting at 0/1.
    pub fn kth(&self, k: u64) -> URational<u64> {
        assert!(k <= self.last);
        if k == 0 {
            return URational::new_unchecked(0, 1);
        }
        rational_binary_search(|&r| self.count_le(r) <= k, u64::from(self.order)).r
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rank_and_select() {
        for n in 1..=64 {
            let sequence = FareySequence::new(n);
            let mut values: Vec<_> = (1..=u64::from(n))
                .flat_map(|b| (0..=b).map(move |a| URational::new(a, b)))
                .collect();
            values.sort_unstable();
            values.dedup();
            for (k, &x) in values.iter().enumerate() {
                assert_eq!(sequence.kth(k as u64), x);
                assert_eq!(sequence.count_le(x), k as u64 + 1);
            }
            for a in 0..=258 {
                let x = URational::new(a, 257);
                assert_eq!(
                    sequence.count_le(x),
                    values.partition_point(|&y| y <= x) as u64
                );
            }
            for b in [2_971_215_073, u64::from(u32::MAX), 1 << 32] {
                for a in [1, 1_836_311_903, b - 1] {
                    let x = URational::new(a, b);
                    assert_eq!(
                        sequence.count_le(x),
                        values.partition_point(|&y| y <= x) as u64
                    );
                }
            }
            assert_eq!(
                sequence.count_le(URational::new(u64::MAX - 1, u64::MAX)),
                values.len() as u64 - 1
            );
        }
    }
}
