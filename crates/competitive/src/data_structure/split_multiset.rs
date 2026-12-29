use super::{AbelianGroup, Invertible, MapAgg, MapMonoid, RemovableHeap};
use std::{cmp::Reverse, collections::BinaryHeap, fmt};

/// Online multiset with a moving rank boundary. Use
/// `EmptyActLazy<AdditiveOperation<T>>` for sums or `EmptyAggActLazy<T>` for medians alone.
/// Each update and each step of the boundary costs amortized O(log N).
/// Lazy deletions can retain O(N) entries for N insertions since the last clear.
/// For large rank changes, maintain a sorted `SqrtFoldVec` and fold its prefix.
pub struct SplitMultiset<M>
where
    M: MapMonoid,
{
    left: RemovableHeap<BinaryHeap<M::Key>>,
    right: RemovableHeap<BinaryHeap<Reverse<M::Key>>>,
    fold: MapAgg<M>,
}

impl<M> Clone for SplitMultiset<M>
where
    M: MapMonoid<Key: Clone>,
{
    fn clone(&self) -> Self {
        Self {
            left: self.left.clone(),
            right: self.right.clone(),
            fold: self.fold.clone(),
        }
    }
}

impl<M> fmt::Debug for SplitMultiset<M>
where
    M: MapMonoid<Key: fmt::Debug>,
    MapAgg<M>: fmt::Debug,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SplitMultiset")
            .field("left", &self.left)
            .field("right", &self.right)
            .field("fold", &self.fold)
            .finish()
    }
}

impl<M> Default for SplitMultiset<M>
where
    M: MapMonoid<Key: Ord>,
{
    fn default() -> Self {
        Self {
            left: RemovableHeap::new(),
            right: RemovableHeap::new(),
            fold: M::agg_unit(),
        }
    }
}

impl<M> FromIterator<M::Key> for SplitMultiset<M>
where
    M: MapMonoid<Key: Ord>,
{
    fn from_iter<I>(iter: I) -> Self
    where
        I: IntoIterator<Item = M::Key>,
    {
        Self {
            left: RemovableHeap::new(),
            right: iter.into_iter().map(Reverse).collect(),
            fold: M::agg_unit(),
        }
    }
}

impl<M> SplitMultiset<M>
where
    M: MapMonoid<Key: Ord, AggMonoid: AbelianGroup>,
{
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.left.len() + self.right.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn clear(&mut self) {
        self.left.clear();
        self.right.clear();
        self.fold = M::agg_unit();
    }

    pub fn insert(&mut self, value: M::Key) {
        if self.left.peek().is_some_and(|x| &value <= x) {
            self.fold = M::agg_operate_key(&self.fold, &value);
            self.left.push(value);
        } else {
            self.right.push(Reverse(value));
        }
    }

    /// Removes one occurrence of a key that must be present.
    pub fn remove(&mut self, value: M::Key) {
        if self.left.peek().is_some_and(|x| &value <= x) {
            M::AggMonoid::rinv_operate_assign(&mut self.fold, &M::single_agg(&value));
            self.left.remove(value);
        } else {
            self.right.remove(Reverse(value));
        }
    }

    /// Aggregates the smallest k keys, counting duplicates.
    pub fn fold_smallest(&mut self, k: usize) -> MapAgg<M> {
        self.split_at(k);
        self.fold.clone()
    }

    /// Lower and upper medians. They coincide for an odd number of keys.
    pub fn median(&mut self) -> Option<(&M::Key, &M::Key)> {
        let n = self.len();
        self.split_at(n.div_ceil(2));
        let lower = self.left.peek()?;
        let upper = if n.is_multiple_of(2) {
            &self.right.peek().unwrap().0
        } else {
            lower
        };
        Some((lower, upper))
    }

    fn split_at(&mut self, k: usize) {
        assert!(k <= self.len());
        while self.left.len() > k {
            let value = self.left.pop().unwrap();
            M::AggMonoid::rinv_operate_assign(&mut self.fold, &M::single_agg(&value));
            self.right.push(Reverse(value));
        }
        while self.left.len() < k {
            let Reverse(value) = self.right.pop().unwrap();
            self.fold = M::agg_operate_key(&self.fold, &value);
            self.left.push(value);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        algebra::{AdditiveOperation, EmptyActLazy, EmptyAggActLazy},
        tools::{Xorshift, testutil::exhaustive_sequences},
    };

    #[test]
    fn fold_smallest() {
        let mut rng = Xorshift::default();
        let mut set = SplitMultiset::<EmptyActLazy<AdditiveOperation<i64>>>::new();
        let mut values = vec![];
        for i in 0..32768 {
            if i % 512 == 0 {
                set.clear();
                values.clear();
            }
            if values.is_empty() || rng.random(0..3) != 0 {
                let x = rng.random(-16..=16);
                values.insert(values.partition_point(|&v| v < x), x);
                set.insert(x);
            } else {
                let j = rng.random(0..values.len());
                set.remove(values.remove(j));
            }
            let k = match i % 8 {
                0 => 0,
                1 => values.len(),
                _ => rng.random(0..=values.len()),
            };
            assert_eq!(set.len(), values.len());
            assert_eq!(set.fold_smallest(k), values[..k].iter().sum::<i64>());
        }
    }

    #[test]
    fn median() {
        for seq in exhaustive_sequences([i32::MIN, 0, i32::MAX], 0..=9) {
            let k = seq.len() / 2;
            let mut set: SplitMultiset<EmptyAggActLazy<i32>> = seq[..k].iter().copied().collect();
            let mut values = seq[..k].to_vec();
            values.sort_unstable();
            for &x in &seq[k..] {
                set.insert(x);
                values.insert(values.partition_point(|&v| v < x), x);
            }
            for x in seq {
                let n = values.len();
                assert_eq!(set.median(), Some((&values[(n - 1) / 2], &values[n / 2])));
                set.remove(x);
                values.remove(values.binary_search(&x).unwrap());
            }
            assert!(set.is_empty());
            assert_eq!(set.median(), None);
        }
    }
}
