use super::{
    BitVector, FibonacciHasheru64, RangeBoundsExt, RankSelectBitSet, RankSelectDictionaries,
    previous_occurrences,
};
use std::{
    hash::{BuildHasher, Hash},
    ops::RangeBounds,
};

/// Offline point assignments and frequency queries. For online queries on a fixed
/// sequence use `WaveletMatrix`. Assignments before the first query are folded into
/// the initial array. The initial length plus the number of operations and twice
/// the query count must each fit in `u32`.
#[derive(Debug, Clone)]
pub struct RangeFrequency<T> {
    values: Vec<T>,
    index: Option<Box<ValueIndex>>,
    operations: Vec<Operation>,
    output_size: usize,
}

impl<T> RangeFrequency<T> {
    pub fn new(array: Vec<T>) -> Self {
        Self {
            values: array,
            index: None,
            operations: Vec::new(),
            output_size: 0,
        }
    }
}

impl<T> RangeFrequency<T>
where
    T: Eq + Hash,
{
    pub fn set(&mut self, index: usize, value: T) {
        if self.operations.is_empty() {
            self.values[index] = value;
            return;
        }
        assert!(index < self.len());
        self.push(value);
        self.operations.push(Operation::Set(index as u32));
    }

    /// Returns the output index. Reversed ranges are empty.
    pub fn query<R>(&mut self, range: R, value: T) -> usize
    where
        R: RangeBounds<usize>,
    {
        let range = range
            .to_range_bounded(0, self.len())
            .expect("invalid range");
        let right = range.end;
        let left = range.start.min(right);
        self.push(value);
        self.operations
            .push(Operation::Query(left as u32, right as u32));
        self.output_size += 1;
        self.output_size - 1
    }

    /// Calls `callback(query_index, count)` once per query, in unspecified order.
    pub fn execute_with_callback(mut self, callback: impl FnMut(usize, usize)) {
        let n = self.len();
        let scan_size = n.saturating_mul(self.output_size) / (n + self.operations.len()).max(1);
        let (mut ids, initial_count, distinct) = if let Some(index) = self.index.take() {
            (index.ids, index.initial, self.values.len())
        } else {
            if scan_size <= 16 {
                let (array, values) = self.values.split_at_mut(n);
                Self::scan(&self.operations, array, values, callback);
                return;
            }
            if self.output_size == self.operations.len() && self.output_size <= n / 8 {
                self.scan_static(callback);
                return;
            }
            let mut initial_count = 0;
            let mut distinct = 0usize;
            let mut ids = Vec::with_capacity(self.values.len());
            for prev in previous_occurrences(&self.values) {
                let id = prev.map_or_else(
                    || {
                        distinct += 1;
                        initial_count += usize::from(ids.len() < n);
                        distinct as u32 - 1
                    },
                    |j| ids[j],
                );
                ids.push(id);
            }
            (ids, initial_count, distinct)
        };
        let (initial, values) = ids.split_at_mut(n);
        if self.output_size == self.operations.len() {
            self.execute_static(initial, values, initial_count, callback);
        } else if scan_size <= 512 {
            Self::scan(&self.operations, initial, values, callback);
        } else {
            self.execute_dynamic(initial, values, distinct, callback);
        }
    }

    pub fn execute(self) -> Vec<usize> {
        let mut results = vec![0; self.output_size];
        self.execute_with_callback(|i, v| results[i] = v);
        results
    }

    fn len(&self) -> usize {
        let len = if std::mem::needs_drop::<T>()
            && let Some(index) = &self.index
        {
            index.ids.len()
        } else {
            self.values.len()
        };
        len - self.operations.len()
    }

    fn push(&mut self, value: T) {
        // Intern owned values as they arrive so duplicate allocations can be released.
        if std::mem::needs_drop::<T>() && (self.index.is_some() || self.values.len() >= 8) {
            let index = self.index.get_or_insert_with(|| {
                let mut index = Box::new(ValueIndex {
                    ids: Vec::with_capacity(self.values.len()),
                    slots: vec![0; 32],
                    hasher: FibonacciHasheru64::randomized(),
                    initial: 0,
                });
                let n = self.values.len() - self.operations.len();
                let mut values = std::mem::take(&mut self.values).into_iter();
                for value in values.by_ref().take(n) {
                    index.push(&mut self.values, value);
                }
                index.initial = self.values.len();
                for value in values {
                    index.push(&mut self.values, value);
                }
                index
            });
            index.push(&mut self.values, value);
        } else {
            self.values.push(value);
        }
    }

    fn scan<U>(
        operations: &[Operation],
        array: &mut [U],
        values: &mut [U],
        mut callback: impl FnMut(usize, usize),
    ) where
        U: Eq,
    {
        let mut output = 0;
        for (&op, value) in operations.iter().zip(values) {
            match op {
                Operation::Set(i) => std::mem::swap(&mut array[i as usize], value),
                Operation::Query(l, r) => {
                    let count = array[l as usize..r as usize]
                        .iter()
                        .filter(|&x| x == value)
                        .count();
                    callback(output, count);
                    output += 1;
                }
            }
        }
    }

    fn scan_static(mut self, mut callback: impl FnMut(usize, usize)) {
        let n = self.len();
        let (array, values) = self.values.split_at_mut(n);
        let queries = self
            .operations
            .iter()
            .zip(values.iter())
            .filter_map(|(&op, v)| match op {
                Operation::Query(l, r) => Some((l, r, v)),
                Operation::Set(_) => None,
            });
        let comparisons: u64 = queries.clone().map(|(l, r, _)| u64::from(r - l)).sum();
        if comparisons <= 4 * n as u64 {
            Self::scan(&self.operations, array, values, callback);
            return;
        }

        // Index only the queried values. A zero count marks an unused bucket during
        // insertion. The initial one cancels in the difference of prefix counts.
        let q = values.len();
        let size = (8 * q).min(n / 2).next_power_of_two();
        let hasher = FibonacciHasheru64::randomized();
        let bucket = |x: &T| hasher.hash_one(x) as usize & (size - 1);
        let mut slots = Vec::with_capacity(size + q);
        slots.resize(size, (&values[0], 0u32, 0u32));
        let mut events = Vec::with_capacity(2 * q);
        for (i, (l, r, value)) in queries.enumerate() {
            let mut id = bucket(value);
            if slots[id].1 == 0 {
                slots[id] = (value, 1, 0);
            } else {
                while slots[id].0 != value {
                    if slots[id].2 == 0 {
                        slots[id].2 = slots.len() as u32;
                        slots.push((value, 1, 0));
                    }
                    id = slots[id].2 as usize;
                }
            }
            events.push((l, 2 * i as u32, id as u32));
            events.push((r, 2 * i as u32 + 1, id as u32));
        }
        events.sort_unstable();
        let mut left = vec![0; q];
        let mut prev = events[0].0 as usize;
        for (pos, edge, id) in events {
            for x in &array[prev..pos as usize] {
                let mut slot = bucket(x);
                loop {
                    let (key, count, next) = &mut slots[slot];
                    *count += u32::from(*key == x);
                    if *next == 0 {
                        break;
                    }
                    slot = *next as usize;
                }
            }
            prev = pos as usize;
            let i = edge as usize / 2;
            let count = slots[id as usize].1;
            if edge % 2 == 0 {
                left[i] = count;
            } else {
                callback(i, (count - left[i]) as usize);
            }
        }
    }

    fn words(initial: &[u32], distinct: usize, width: usize) -> Vec<u64> {
        let mut words = vec![0u64; distinct * width];
        for (i, &v) in initial.iter().enumerate() {
            words[v as usize * width + i / 64] |= 1 << (i % 64);
        }
        words
    }

    fn execute_static(
        self,
        initial: &[u32],
        values: &mut [u32],
        distinct: usize,
        mut callback: impl FnMut(usize, usize),
    ) {
        let n = initial.len();
        let queries = self
            .operations
            .iter()
            .zip(values.iter())
            .filter_map(|(&op, &v)| match op {
                Operation::Query(l, r) => Some((l, r, v)),
                Operation::Set(_) => None,
            });
        let width = n.div_ceil(64);
        // Allow a linear setup cost and a word budget proportional to the queries.
        if distinct <= 96
            && width.saturating_mul(distinct) <= width * 8 + self.output_size + self.output_size / 2
        {
            drop(self.values);
            let words = Self::words(initial, distinct, width);
            let ranks = BitVector::from_words(&words, words.len() * 64);
            for (i, (l, r, v)) in queries.enumerate() {
                let start = v as usize * width * 64;
                let count = if (v as usize) < distinct {
                    ranks.rank1(start + r as usize) - ranks.rank1(start + l as usize)
                } else {
                    0
                };
                callback(i, count);
            }
            return;
        }
        let mut offsets = vec![0u32; n + 2];
        for (l, r, value) in queries.clone() {
            if (value as usize) < distinct {
                offsets[l as usize] += 1;
                offsets[r as usize] += 1;
            }
        }
        for i in 0..=n {
            offsets[i + 1] += offsets[i];
        }
        let mut events = vec![(0, 0); offsets[n] as usize];
        for (i, (l, r, value)) in queries.enumerate() {
            if value as usize >= distinct {
                callback(i, 0);
                continue;
            }
            // Fill backwards so the left endpoint is visited first even for an empty range.
            for (side, pos) in [(1, r), (0, l)] {
                offsets[pos as usize] -= 1;
                events[offsets[pos as usize] as usize] = (value, 2 * i as u32 + side);
            }
        }
        // Each event now owns its value id, freeing the query slots for left counts.
        let left = values;
        let mut count = vec![0u32; distinct];
        for (i, range) in offsets.windows(2).enumerate() {
            for &(value, index) in &events[range[0] as usize..range[1] as usize] {
                let j = index as usize / 2;
                let frequency = count[value as usize];
                if index & 1 == 0 {
                    left[j] = frequency;
                } else {
                    callback(j, (frequency - left[j]) as usize);
                }
            }
            if i < n {
                count[initial[i] as usize] += 1;
            }
        }
    }

    fn execute_dynamic(
        self,
        initial: &mut [u32],
        values: &[u32],
        distinct: usize,
        mut callback: impl FnMut(usize, usize),
    ) {
        drop(self.values);
        let width = initial.len().div_ceil(64);
        if distinct <= 96 && width.saturating_mul(distinct) <= u32::MAX as usize / 64 {
            let words = Self::words(initial, distinct, width);
            let mut active = RankSelectBitSet::from_words(&words, words.len() * 64);
            let mut output = 0;
            let stride = width * 64;
            for (&op, &value) in self.operations.iter().zip(values) {
                let start = value as usize * stride;
                match op {
                    Operation::Set(i) => {
                        let i = i as usize;
                        let old = std::mem::replace(&mut initial[i], value);
                        active.set(old as usize * stride + i, false);
                        active.set(start + i, true);
                    }
                    Operation::Query(l, r) => {
                        callback(
                            output,
                            active.rank1(start + r as usize) - active.rank1(start + l as usize),
                        );
                        output += 1;
                    }
                }
            }
            return;
        }
        #[derive(Clone, Copy)]
        enum Event {
            Change(u32, bool),
            Query(u32, u32, u32),
        }
        // Low bit: queried. Each assignment reserves both insertion and removal.
        let mut offsets = vec![0usize; distinct];
        for &value in initial.iter() {
            offsets[value as usize] += 4;
        }
        for (&op, &value) in self.operations.iter().zip(values) {
            let pos = &mut offsets[value as usize];
            match op {
                Operation::Set(_) => *pos += 4,
                Operation::Query(..) => *pos = (*pos + 2) | 1,
            }
        }
        let mut total = 0;
        for pos in &mut offsets {
            if *pos & 1 == 0 {
                *pos = usize::MAX;
            } else {
                let count = *pos / 2;
                *pos = total;
                total += count;
            }
        }
        let mut events = vec![Event::Change(0, false); total];
        let mut push = |value: u32, event| {
            let pos = &mut offsets[value as usize];
            if *pos != usize::MAX {
                events[*pos] = event;
                *pos += 1;
            }
        };
        for (i, &value) in initial.iter().enumerate() {
            push(value, Event::Change(i as u32, true));
        }
        let mut output = 0;
        for (&op, &value) in self.operations.iter().zip(values) {
            match op {
                Operation::Set(i) => {
                    let old = std::mem::replace(&mut initial[i as usize], value);
                    push(old, Event::Change(i, false));
                    push(value, Event::Change(i, true));
                }
                Operation::Query(l, r) => {
                    push(value, Event::Query(l, r, output));
                    output += 1;
                }
            }
        }
        for (i, &value) in initial.iter().enumerate() {
            push(value, Event::Change(i as u32, false));
        }
        let mut active = RankSelectBitSet::new(initial.len());
        for event in events {
            match event {
                Event::Change(i, value) => active.set(i as usize, value),
                Event::Query(l, r, index) => {
                    let count = active.rank1(r as usize) - active.rank1(l as usize);
                    callback(index as usize, count);
                }
            }
        }
    }
}

#[derive(Debug, Clone)]
struct ValueIndex {
    ids: Vec<u32>,
    slots: Vec<u32>,
    hasher: FibonacciHasheru64,
    initial: usize,
}

impl ValueIndex {
    fn push<T>(&mut self, keys: &mut Vec<T>, value: T)
    where
        T: Eq + Hash,
    {
        if keys.len() * 2 == self.slots.len() {
            self.slots = vec![0; self.slots.len() * 2];
            for (i, key) in keys.iter().enumerate() {
                let mut pos = self.hasher.hash_one(key) as usize & (self.slots.len() - 1);
                while self.slots[pos] != 0 {
                    pos = (pos + 1) & (self.slots.len() - 1);
                }
                self.slots[pos] = i as u32 + 1;
            }
        }
        let mut pos = self.hasher.hash_one(&value) as usize & (self.slots.len() - 1);
        while self.slots[pos] != 0 && keys[self.slots[pos] as usize - 1] != value {
            pos = (pos + 1) & (self.slots.len() - 1);
        }
        if self.slots[pos] == 0 {
            keys.push(value);
            self.slots[pos] = keys.len() as u32;
        }
        self.ids.push(self.slots[pos] - 1);
    }
}

#[derive(Debug, Clone, Copy)]
enum Operation {
    Set(u32),
    Query(u32, u32),
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        rand,
        tools::{WithEmptySegment as Wes, Xorshift},
    };
    use std::hash::Hasher;

    #[derive(Clone, Eq, PartialEq)]
    struct Key(usize);

    impl Hash for Key {
        fn hash<H: Hasher>(&self, state: &mut H) {
            state.write_usize(self.0 / 4);
        }
    }

    #[test]
    fn test_range_frequency() {
        fn check<T>(rng: &mut Xorshift, n: usize, kinds: usize, key: impl Fn(usize) -> T)
        where
            T: Clone + Hash + Eq,
        {
            for changes in [0, 1, 50] {
                let mut a: Vec<_> = if (190..=194).contains(&n) {
                    (0..n).map(|i| i / 2).collect()
                } else {
                    rng.random_iter(0..kinds).take(n).collect()
                };
                let mut rf = RangeFrequency::new(a.iter().copied().map(&key).collect());
                let mut expected = vec![];
                if n != 0 && changes == 1 {
                    let j = rng.random(0..n);
                    let old = a[j];
                    assert_eq!(rf.query(j..=j, key(old)), expected.len());
                    expected.push(1);
                    a[j] = old + 1;
                    rf.set(j, key(a[j]));
                }
                let query_count = match n {
                    33 | 34 | 1025..=1051 => Some(n),
                    799..=801 => Some(100),
                    _ => None,
                };
                for i in 0..query_count.unwrap_or(100) {
                    if n > 0 && changes > 1 && i <= changes {
                        rand!(rng, j: 0..n, v: 0..kinds);
                        // One index is assigned repeatedly, also with its current value.
                        let j = if i % 4 < 2 { n / 2 } else { j };
                        let v = if i % 4 == 1 { a[j] } else { v };
                        rf.set(j, key(v));
                        a[j] = v;
                    }
                    let (l, r) = if i % 8 == 0 {
                        (n / 2, n / 2)
                    } else {
                        rng.random(Wes(n))
                    };
                    for offset in (0..kinds + 4).step_by(3) {
                        let v = (i + offset) % (kinds + 4) + 1;
                        assert_eq!(rf.query(l..r, key(v)), expected.len());
                        expected.push(a[l..r].iter().filter(|&&x| x == v).count());
                        if query_count.is_some() {
                            break;
                        }
                        if l < r {
                            rf.query(r + i % 2 * n..l, key(v));
                            expected.push(0);
                        }
                    }
                }
                let mut results = vec![None; expected.len()];
                rf.clone()
                    .execute_with_callback(|i, v| assert_eq!(results[i].replace(v), None));
                assert!(results.into_iter().flatten().eq(expected.iter().copied()));
                assert_eq!(rf.execute(), expected);
            }
        }

        let mut rng = Xorshift::default();
        let sizes: Vec<_> = (0..50).map(|_| rng.random(1..200)).collect();
        for n in sizes.into_iter().chain([
            0, 1, 7, 8, 9, 33, 34, 63, 64, 65, 127, 128, 129, 190, 192, 194, 1025, 1026, 1050,
            1051, 2047, 2048,
        ]) {
            let kinds = if n % 2 == 0 && n < 190 { 20 } else { 128 };
            check(&mut rng, n, kinds, |v| v);
        }
        for n in [0, 1, 7, 8, 9, 192, 1026] {
            check(&mut rng, n, 128, |v| v.to_string());
        }
        // With 100 queries, n = 800 is the first size that indexes only query keys.
        // Four values share a hash, and 100 is queried without the other three.
        for n in 799..=801 {
            check(&mut rng, n, 128, Key);
        }
        for distinct in 95..=97 {
            check(&mut rng, 2048, distinct - 5, |v| v.to_string());
        }
    }
}
