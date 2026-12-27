use super::{RadixSortKey, RankSelectBitSet, RankSelectDictionaries, SliceSortExt};

/// Counts pairs `i < j` with `a[i] > a[j]`.
/// Use `static_range_inversions` for many intervals of the same sequence.
pub fn inversion_count<T>(a: &[T]) -> u64
where
    T: RadixSortKey,
{
    let order = stable_order(a);
    count_crossings(order.into_iter().map(|(_, i)| i))
}

/// Minimum adjacent swaps from `a` to `b`, or None for different multisets.
pub fn adjacent_swap_distance<T>(a: &[T], b: &[T]) -> Option<u64>
where
    T: RadixSortKey,
{
    if a.len() != b.len() {
        return None;
    }
    let mut target = vec![0; a.len()];
    // Crossing two equal values can only increase the number of swaps.
    for ((x, i), (y, j)) in stable_order(a).into_iter().zip(stable_order(b)) {
        if x != y {
            return None;
        }
        target[i as usize] = j;
    }
    Some(count_crossings(target.into_iter()))
}

fn stable_order<T>(a: &[T]) -> Vec<(T, u32)>
where
    T: RadixSortKey,
{
    let mut order: Vec<_> = a.iter().copied().zip(0..a.len() as u32).collect();
    order.radix_sort_by_key(|&(x, _)| x);
    order
}

fn count_crossings(order: impl ExactSizeIterator<Item = u32>) -> u64 {
    let mut count = 0;
    if order.len() <= u64::BITS as usize {
        let mut seen = 0u64;
        for j in order {
            count += (seen >> j).count_ones() as u64;
            seen |= 1 << j;
        }
        return count;
    }
    let mut seen = RankSelectBitSet::new(order.len());
    for (i, j) in order.enumerate() {
        count += (i - seen.rank1(j as usize)) as u64;
        seen.set(j as usize, true);
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::{
        Xorshift,
        testutil::{exhaustive_sequences, sequence_cases},
    };
    use std::collections::{HashMap, VecDeque};

    #[test]
    fn test_inversion_count() {
        let mut rng = Xorshift::default();
        for a in exhaustive_sequences([i64::MIN, 0, i64::MAX], 0..=9).chain(sequence_cases(
            &mut rng,
            -100..=100,
            0..=1025,
        )) {
            let mut expected = 0;
            for (i, x) in a.iter().enumerate() {
                expected += a[..i].iter().filter(|&y| y > x).count() as u64;
            }
            assert_eq!(inversion_count(&a), expected);
        }
        let n = 100_000u64;
        let descending: Vec<_> = (0..n).rev().collect();
        assert_eq!(inversion_count(&descending), n * (n - 1) / 2);
    }

    #[test]
    fn test_adjacent_swap_distance() {
        for a in exhaustive_sequences(0..3, 0..=6) {
            let mut distance = HashMap::from([(a.clone(), 0)]);
            let mut queue = VecDeque::from([a.clone()]);
            while let Some(b) = queue.pop_front() {
                let d = distance[&b];
                assert_eq!(adjacent_swap_distance(&a, &b), Some(d));
                for i in 1..b.len() {
                    let mut c = b.clone();
                    c.swap(i - 1, i);
                    distance.entry(c.clone()).or_insert_with(|| {
                        queue.push_back(c);
                        d + 1
                    });
                }
            }
            if a.len() <= 4 {
                for b in exhaustive_sequences(0..3, 0..=4) {
                    let expected = distance.get(&b).copied();
                    assert_eq!(adjacent_swap_distance(&a, &b), expected);
                }
            }
        }
    }
}
