use super::{RankSelectBitSet, RankSelectDictionaries, previous_occurrences};
use std::hash::Hash;

pub fn static_range_count_distinct<T>(a: &[T], queries: &[(usize, usize)]) -> Vec<u32>
where
    T: Eq + Hash,
{
    let end = queries.iter().map(|&(_, r)| r).max().unwrap_or(0);
    let a = &a[..end];
    let mut offsets = vec![0u32; end + 2];
    for &(_, r) in queries {
        offsets[r] += 1;
    }
    for r in 0..=end {
        offsets[r + 1] += offsets[r];
    }
    let mut order = vec![(0, 0); queries.len()];
    for (i, &(l, r)) in queries.iter().enumerate() {
        offsets[r] -= 1;
        order[offsets[r] as usize] = (l as u32, i as u32);
    }
    let mut repeated = RankSelectBitSet::new(end);
    let mut ans = vec![0; queries.len()];
    let mut distinct = 0;
    let mut first = 0;
    let mut boundary = 0;
    let mut pending = 0;
    for (i, previous) in previous_occurrences(a).enumerate() {
        if let Some(j) = previous {
            repeated.set(j, true);
            if j < boundary {
                pending -= 1;
            }
        } else {
            distinct += 1;
        }
        // Once every key from before the boundary has reappeared, no last occurrence precedes it.
        if pending == 0 {
            first = boundary;
            boundary = i + 1;
            pending = distinct;
        }
        // Only the last occurrence of each value in the prefix is unmarked.
        for &(l, j) in &order[offsets[i + 1] as usize..offsets[i + 2] as usize] {
            ans[j as usize] = if l as usize <= first {
                distinct
            } else {
                distinct + repeated.rank1(l as usize) as u32 - l
            };
        }
    }
    ans
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::{Xorshift, testutil::exhaustive_sequences};
    use std::collections::HashSet;

    #[derive(Eq, PartialEq, Hash)]
    struct Key(usize);

    #[test]
    fn test_static_range_count_distinct() {
        for values in exhaustive_sequences(0..3, 0..=7) {
            let array: Vec<_> = values.into_iter().map(Key).collect();
            for end in 0..=array.len() {
                let mut queries: Vec<_> = (0..=end)
                    .flat_map(|l| (l..=end).map(move |r| (l, r)))
                    .collect();
                queries.reverse();
                let expected: Vec<_> = queries
                    .iter()
                    .map(|&(l, r)| array[l..r].iter().collect::<HashSet<_>>().len() as u32)
                    .collect();
                assert_eq!(static_range_count_distinct(&array, &queries), expected);
            }
            assert!(static_range_count_distinct(&array, &[]).is_empty());
        }
        let mut rng = Xorshift::default();
        for n in [63, 64, 65, 1024, 65537] {
            let a: Vec<_> = (0..n).map(|_| rng.random(0..1024)).collect();
            let mut queries = vec![(0, n), (n, n), (0, 0), (0, n)];
            for _ in 0..128 {
                let l = rng.random(0..=n);
                queries.push((l, rng.random(l..=n)));
            }
            for ((l, r), answer) in queries
                .iter()
                .copied()
                .zip(static_range_count_distinct(&a, &queries))
            {
                let expected = a[l..r].iter().collect::<HashSet<_>>().len();
                assert_eq!(answer as usize, expected);
            }
        }
    }
}
