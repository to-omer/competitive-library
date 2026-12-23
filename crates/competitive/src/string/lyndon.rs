/// Yields the boundaries of the nonincreasing Lyndon factors, including 0 and s.len().
pub fn lyndon_factorization<T>(s: &[T]) -> impl Iterator<Item = usize> + '_
where
    T: Ord,
{
    let mut start = 0;
    std::iter::once(0).chain(
        std::iter::from_fn(move || {
            if start == s.len() {
                return None;
            }
            let (end, period) = factor_group(start, s.len(), |i| &s[i]);
            let first = start + period;
            start = end;
            Some((first..=end).step_by(period))
        })
        .flatten(),
    )
}

/// Returns the first start of a lexicographically minimal rotation, or 0 for an empty slice.
pub fn minimum_rotation<T>(s: &[T]) -> usize
where
    T: Ord,
{
    let n = s.len();
    let mut start = 0;
    while start < n {
        let (end, _) = factor_group(start, 2 * n, |i| &s[if i < n { i } else { i - n }]);
        if end >= n {
            return start;
        }
        start = end;
    }
    0
}

fn factor_group<T>(start: usize, n: usize, at: impl Fn(usize) -> T) -> (usize, usize)
where
    T: Ord,
{
    let mut i = start;
    let mut j = start + 1;
    while j < n {
        match at(i).cmp(&at(j)) {
            std::cmp::Ordering::Greater => break,
            std::cmp::Ordering::Less => i = start,
            std::cmp::Ordering::Equal => i += 1,
        }
        j += 1;
    }
    let period = j - i;
    (j - (j - start) % period, period)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::testutil::exhaustive_sequences;

    #[test]
    fn test_lyndon_factorization() {
        for s in exhaustive_sequences(0..3, 0..=10) {
            let cuts: Vec<_> = lyndon_factorization(&s).collect();
            assert_eq!(cuts.first(), Some(&0));
            assert_eq!(cuts.last(), Some(&s.len()));
            let mut prev = None;
            for w in cuts.windows(2) {
                let t = &s[w[0]..w[1]];
                assert!(!t.is_empty() && (1..t.len()).all(|i| t < &t[i..]));
                assert!(prev.is_none_or(|p| p >= t));
                prev = Some(t);
            }
        }
    }

    #[test]
    fn test_minimum_rotation() {
        for s in exhaustive_sequences(0..3, 0..=10) {
            let double = s.repeat(2);
            let expected = (0..s.len())
                .min_by_key(|&i| &double[i..i + s.len()])
                .unwrap_or(0);
            assert_eq!(minimum_rotation(&s), expected);
        }
    }
}
