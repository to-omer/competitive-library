#[derive(Clone, Debug)]
pub struct PrefixSubstringLcs {
    n: usize,
    stride: usize,
    rows: Vec<u32>,
    blocks: Vec<(u64, u32)>,
}

impl PrefixSubstringLcs {
    pub fn new<T>(s: &[T], t: &[T]) -> Self
    where
        T: Eq,
    {
        let n = t.len();
        let stride = n.div_ceil(64).max(64);
        let width = n / 64 + 1;
        let mut rows = Vec::with_capacity((s.len() + 1) * n);
        let mut blocks = Vec::with_capacity((s.len() + 1) * (n / stride + 1) * width);
        let mut row: Vec<_> = (1..=n as u32).collect();
        let mut bits = vec![0u64; width];
        for x in std::iter::once(None).chain(s.iter().map(Some)) {
            if let Some(x) = x {
                let mut left = 0;
                for (top, y) in row.iter_mut().zip(t) {
                    if x == y || left > *top {
                        std::mem::swap(&mut left, top);
                    }
                }
            }
            // A positive threshold occurs at most once in a row. Store its
            // presence and the count of smaller thresholds at each checkpoint.
            rows.extend_from_slice(&row);
            bits.fill(0);
            let mut zeros = 0;
            for chunk in std::iter::once(&row[..0]).chain(row.chunks_exact(stride)) {
                for &v in chunk {
                    if v == 0 {
                        zeros += 1;
                    } else {
                        bits[v as usize / 64] |= 1u64 << (v % 64);
                    }
                }
                let mut count = zeros;
                for &mask in &bits {
                    blocks.push((mask, count));
                    count += mask.count_ones();
                }
            }
        }
        Self {
            n,
            stride,
            rows,
            blocks,
        }
    }

    /// Length of a longest common subsequence of s[..a] and t[b..c].
    pub fn query(&self, a: usize, b: usize, c: usize) -> usize {
        let k = c / self.stride;
        let offset = (a * (self.n / self.stride + 1) + k) * (self.n / 64 + 1);
        let (mask, count) = self.blocks[offset + b / 64];
        let before = count + (mask << (63 - b % 64)).count_ones();
        // Entry j is the first left endpoint where including t[j] gains one.
        // All j < b pass the threshold, so subtract them from the prefix count.
        let rest = &self.rows[a * self.n + k * self.stride..a * self.n + c];
        let tail: u32 = rest.iter().map(|&x| u32::from(x <= b as u32)).sum();
        (before + tail) as usize - b
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::{Xorshift, testutil::exhaustive_sequences};

    #[test]
    fn test_prefix_substring_lcs() {
        let mut rng = Xorshift::default();
        let small = exhaustive_sequences(0..2, 0..=6)
            .flat_map(|s| exhaustive_sequences(0..2, 0..=6).map(move |t| (s.clone(), t)));
        let boundaries = [63, 64, 65, 127, 128, 129].map(|n| {
            (
                rng.random_iter(0..4).take(40).collect(),
                rng.random_iter(0..4).take(n).collect(),
            )
        });
        let wide = (vec![0, 1], (0..4).cycle().take(4097).collect());
        for (s, t) in small.chain(boundaries).chain([wide]) {
            let lcs = PrefixSubstringLcs::new(&s, &t);
            for b in (0..=t.len()).step_by(if t.len() > 4096 { 63 } else { 1 }) {
                let mut dp = vec![0; t.len() + 1];
                for a in 0..=s.len() {
                    let mut diag = 0;
                    for c in b..=t.len() {
                        let old = dp[c];
                        if a > 0 && c > b {
                            dp[c] = if s[a - 1] == t[c - 1] {
                                diag + 1
                            } else {
                                dp[c].max(dp[c - 1])
                            };
                        }
                        diag = old;
                        assert_eq!(lcs.query(a, b, c), dp[c]);
                    }
                }
            }
        }
    }
}
