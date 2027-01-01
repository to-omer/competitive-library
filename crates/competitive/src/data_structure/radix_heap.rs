macro_rules! define_radix_heap {
    ($name:ident, $key:ty, $buckets:expr) => {
        /// A min-priority queue whose removed keys are monotonically nondecreasing.
        ///
        /// Use a `DaryHeap` or `BinaryHeap` if new keys can be smaller than the
        /// last removed key. For small queues, `BinaryHeap` can be faster even
        /// with monotone keys.
        ///
        /// Values with equal keys have no specified removal order.
        #[derive(Clone, Debug)]
        pub struct $name<T> {
            buckets: [Vec<($key, T)>; $buckets],
            last: $key,
            len: usize,
            nonempty: u64,
        }

        impl<T> $name<T> {
            pub fn new() -> Self {
                Self {
                    buckets: std::array::from_fn(|_| Vec::new()),
                    last: 0,
                    len: 0,
                    nonempty: 0,
                }
            }

            pub fn len(&self) -> usize {
                self.len
            }

            pub fn is_empty(&self) -> bool {
                self.len == 0
            }

            /// Inserts a value whose key is not less than the key most recently removed.
            ///
            /// # Panics
            ///
            /// Panics if `key` is less than the key most recently removed.
            #[inline]
            pub fn push(&mut self, key: $key, value: T) {
                assert!(key >= self.last, "key is less than the last removed key");
                let index = Self::bucket_index(key, self.last);
                Self::insert(&mut self.buckets, &mut self.nonempty, index, (key, value));
                self.len += 1;
            }

            #[inline]
            pub fn pop(&mut self) -> Option<($key, T)> {
                if let Some(entry) = self.buckets[0].pop() {
                    self.len -= 1;
                    return Some(entry);
                }
                if self.nonempty == 0 {
                    return None;
                }
                let index = self.nonempty.trailing_zeros() as usize + 1;
                self.nonempty &= self.nonempty - 1;
                self.len -= 1;
                if self.buckets[index].len() == 1 {
                    let entry = self.buckets[index].pop().unwrap();
                    self.last = entry.0;
                    return Some(entry);
                }
                self.last = self.buckets[index]
                    .iter()
                    .map(|&(key, _)| key)
                    .min()
                    .unwrap();
                // Every key in this bucket moves strictly below `index`.
                let (lower, rest) = self.buckets.split_at_mut(index);
                for (key, value) in rest[0].drain(..) {
                    let target = Self::bucket_index(key, self.last);
                    Self::insert(lower, &mut self.nonempty, target, (key, value));
                }
                self.buckets[0].pop()
            }

            pub fn clear(&mut self) {
                for bucket in &mut self.buckets {
                    bucket.clear();
                }
                self.last = 0;
                self.len = 0;
                self.nonempty = 0;
            }

            #[inline]
            fn insert(
                buckets: &mut [Vec<($key, T)>],
                nonempty: &mut u64,
                index: usize,
                entry: ($key, T),
            ) {
                if index != 0 {
                    *nonempty |= 1 << (index - 1);
                }
                buckets[index].push(entry);
            }

            #[inline]
            fn bucket_index(key: $key, last: $key) -> usize {
                (<$key>::BITS - (key ^ last).leading_zeros()) as usize
            }
        }

        impl<T> Default for $name<T> {
            fn default() -> Self {
                Self::new()
            }
        }
    };
}

define_radix_heap!(RadixHeapU32, u32, 33);
define_radix_heap!(RadixHeapU64, u64, 65);

#[cfg(kani)]
mod verification {
    use super::*;

    macro_rules! proof_buckets {
        ($name:ident, $heap:ident, $key:ty) => {
            #[kani::proof]
            fn $name() {
                let last: $key = kani::any();
                let a: $key = kani::any();
                let b: $key = kani::any();
                kani::assume(last <= a && last <= b);
                let ai = $heap::<()>::bucket_index(a, last);
                let bi = $heap::<()>::bucket_index(b, last);
                kani::assert(
                    ai <= <$key>::BITS as usize && ((ai == 0) == (a == last)),
                    concat!(
                        "For all monotone ",
                        stringify!($key),
                        " keys, the radix bucket index is in bounds and bucket zero contains exactly the last removed key",
                    ),
                );
                if ai < bi {
                    kani::assert(
                        a < b,
                        concat!(
                            "For all ",
                            stringify!($key),
                            " keys not below last, every key in an earlier radix bucket is smaller than every key in a later bucket",
                        ),
                    );
                }
                if ai == bi && ai > 0 && a <= b {
                    kani::assert(
                        $heap::<()>::bucket_index(b, a) < ai,
                        concat!(
                            "For all ",
                            stringify!($key),
                            " keys, choosing the minimum of a nonzero bucket as the new last moves every member to a strictly earlier bucket",
                        ),
                    );
                }
                kani::cover!(last == 0 && a == 1 << (<$key>::BITS - 1) && b == <$key>::MAX);
                kani::cover!(last == <$key>::MAX && ai == 0 && bi == 0);
            }
        };
    }

    proof_buckets!(proof_buckets_u32, RadixHeapU32, u32);
    proof_buckets!(proof_buckets_u64, RadixHeapU64, u64);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::Xorshift;
    use crate::tools::testutil::{exhaustive_sequences, integer_boundary_values};
    use std::{cmp::Reverse, collections::BinaryHeap};

    #[test]
    fn test_radix_heap() {
        macro_rules! check {
            ($heap:ident, $key:ty) => {{
                let mut rng = Xorshift::default();
                let mut cases: Vec<_> = exhaustive_sequences(0..3, 0..=6).collect();
                let boundaries = integer_boundary_values!($key);
                cases.push(boundaries.iter().chain(&boundaries).copied().collect());
                for values in cases {
                    let mut actual = $heap::new();
                    let mut expected: Vec<_> = values
                        .iter()
                        .copied()
                        .enumerate()
                        .map(|(i, key)| (key, i))
                        .collect();
                    rng.shuffle(&mut expected);
                    for &(key, value) in &expected {
                        actual.push(key, value);
                    }
                    let mut cleared = actual.clone();
                    cleared.pop();
                    cleared.clear();
                    assert_eq!(cleared.len(), 0);
                    assert!(cleared.is_empty());
                    assert_eq!(cleared.pop(), None);
                    let pair = (<$key>::MIN, values.len());
                    cleared.push(pair.0, pair.1);
                    assert_eq!(cleared.pop(), Some(pair));
                    assert_eq!(cleared.pop(), None);
                    for &(key, value) in &expected {
                        cleared.push(key, value);
                    }
                    expected.sort();
                    for mut heap in [actual, cleared] {
                        let mut result = Vec::new();
                        while let Some(pair) = heap.pop() {
                            result.push(pair);
                        }
                        assert!(result.windows(2).all(|w| w[0].0 <= w[1].0));
                        result.sort();
                        assert_eq!(result, expected);
                    }
                }
                let mut actual = $heap::new();
                let mut expected = BinaryHeap::new();
                let mut rng = Xorshift::default();
                for value in 0..4096 {
                    let key = rng.rand(1_000_000) as $key;
                    actual.push(key, value);
                    expected.push(Reverse((key, value)));
                }
                for value in 4096..104_096 {
                    let (key, _) = actual.pop().unwrap();
                    let Reverse((expected_key, _)) = expected.pop().unwrap();
                    assert_eq!(key, expected_key);
                    let key = key.saturating_add(rng.rand(1_000_000) as $key);
                    actual.push(key, value);
                    expected.push(Reverse((key, value)));
                }
                while let Some((key, _)) = actual.pop() {
                    let Reverse((expected_key, _)) = expected.pop().unwrap();
                    assert_eq!(key, expected_key);
                }
                assert!(expected.is_empty());
                assert!(actual.is_empty());
            }};
        }

        check!(RadixHeapU32, u32);
        check!(RadixHeapU64, u64);
    }
}
