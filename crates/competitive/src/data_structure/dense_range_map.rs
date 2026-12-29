use super::DaryBitSet;

/// A map of disjoint constant intervals on `0..n`. Unlike `RangeMap`, it returns
/// endpoints by value and uses O(n / 64) blocks plus storage for their values.
/// Prefer `RangeMap` for sparse coordinates or frequent full traversals.
#[derive(Clone, Debug)]
pub struct DenseRangeMap<V> {
    len: usize,
    blocks: Vec<Block<V>>,
    nonempty: Option<Box<DaryBitSet>>,
}

impl<V> Default for DenseRangeMap<V> {
    fn default() -> Self {
        Self::new(0)
    }
}

impl<V> DenseRangeMap<V> {
    /// Creates an empty map on `0..n`.
    pub fn new(n: usize) -> Self {
        let count = n.div_ceil(64);
        Self {
            len: n,
            blocks: (0..count)
                .map(|_| Block {
                    bounds: Bounds::default(),
                    values: Vec::new(),
                })
                .collect(),
            nonempty: (count > 1).then(|| Box::new(DaryBitSet::new(count))),
        }
    }

    pub fn clear(&mut self) {
        for (i, b) in self.blocks.iter_mut().enumerate() {
            if b.bounds.starts != 0 {
                b.bounds = Bounds::default();
                b.values.clear();
                if let Some(index) = &mut self.nonempty {
                    index.set(i, false);
                }
            }
        }
    }

    pub fn contains_key(&self, key: &usize) -> bool {
        self.get(key).is_some()
    }

    pub fn get(&self, key: &usize) -> Option<&V> {
        self.get_range_value(key).map(|(_, v)| v)
    }

    pub fn get_range_value(&self, key: &usize) -> Option<((usize, usize), &V)> {
        if *key >= self.len {
            return None;
        }
        self.get_left_if(&(key + 1), |r, _| *key < r.1)
    }

    pub fn insert(&mut self, range: (usize, usize), value: V)
    where
        V: Clone + Eq,
    {
        self.insert_with(range, value, |_, _| {});
    }

    /// Reports the overwritten portions of the old intervals in order.
    pub fn insert_with<F>(&mut self, range: (usize, usize), value: V, f: F)
    where
        V: Clone + Eq,
        F: FnMut((usize, usize), V),
    {
        self.update(range, Some(value), V::eq, f);
    }

    pub fn remove(&mut self, range: (usize, usize))
    where
        V: Clone,
    {
        self.drain_with(range, |_, _| {});
    }

    pub fn get_left_if<F>(&self, key: &usize, mut pred: F) -> Option<((usize, usize), &V)>
    where
        F: FnMut(&(usize, usize), &V) -> bool,
    {
        let i = self.prev((*key).min(self.len))?;
        let (range, v) = self.entry(i);
        pred(&range, v).then_some((range, v))
    }

    pub fn get_right_if<F>(&self, key: &usize, mut pred: F) -> Option<((usize, usize), &V)>
    where
        F: FnMut(&(usize, usize), &V) -> bool,
    {
        let i = self.next(*key)?;
        let (range, v) = self.entry(i);
        pred(&range, v).then_some((range, v))
    }

    pub fn pop_left_if<F>(&mut self, key: &usize, pred: F) -> Option<((usize, usize), V)>
    where
        F: FnMut(&(usize, usize), &V) -> bool,
    {
        let ((i, _), _) = self.get_left_if(key, pred)?;
        Some(self.take(i))
    }

    pub fn pop_right_if<F>(&mut self, key: &usize, pred: F) -> Option<((usize, usize), V)>
    where
        F: FnMut(&(usize, usize), &V) -> bool,
    {
        let ((i, _), _) = self.get_right_if(key, pred)?;
        Some(self.take(i))
    }

    pub fn drain_with<F>(&mut self, range: (usize, usize), f: F)
    where
        V: Clone,
        F: FnMut((usize, usize), V),
    {
        self.update(range, None, |_, _| false, f);
    }

    pub fn iter(&self) -> impl DoubleEndedIterator<Item = ((usize, usize), &V)> {
        self.blocks
            .iter()
            .enumerate()
            .flat_map(|(i, b)| b.bounds.ranges(i).zip(b.values.iter()))
    }

    pub fn iter_mut(&mut self) -> impl DoubleEndedIterator<Item = ((usize, usize), &mut V)> {
        self.blocks
            .iter_mut()
            .enumerate()
            .flat_map(|(i, b)| b.bounds.ranges(i).zip(b.values.iter_mut()))
    }

    pub fn keys(&self) -> impl DoubleEndedIterator<Item = (usize, usize)> {
        self.iter().map(|(r, _)| r)
    }

    pub fn values(&self) -> impl DoubleEndedIterator<Item = &V> {
        self.iter().map(|(_, v)| v)
    }

    pub fn values_mut(&mut self) -> impl DoubleEndedIterator<Item = &mut V> {
        self.iter_mut().map(|(_, v)| v)
    }

    #[inline]
    fn prev(&self, end: usize) -> Option<usize> {
        let last = end.checked_sub(1)?;
        let mut b = last / 64;
        let mut mask = self.blocks[b].bounds.starts & (u64::MAX >> (63 - last % 64));
        if mask == 0 {
            b = self.nonempty.as_ref()?.prev_one(b)?;
            mask = self.blocks[b].bounds.starts;
        }
        Some(b * 64 + 63 - mask.leading_zeros() as usize)
    }

    #[inline]
    fn next(&self, start: usize) -> Option<usize> {
        let mut b = start / 64;
        let mut mask = self.blocks.get(b)?.bounds.starts & (u64::MAX << (start % 64));
        if mask == 0 {
            b = self.nonempty.as_ref()?.next_one(b + 1)?;
            mask = self.blocks[b].bounds.starts;
        }
        Some(b * 64 + mask.trailing_zeros() as usize)
    }

    fn is_start(&self, l: usize) -> bool {
        self.blocks[l / 64].bounds.starts >> (l % 64) & 1 != 0
    }

    fn entry(&self, l: usize) -> ((usize, usize), &V) {
        let b = &self.blocks[l / 64];
        ((l, b.bounds.end(l)), &b.values[b.bounds.rank(l)])
    }

    #[inline]
    fn put(&mut self, (l, r): (usize, usize), v: V) {
        let b = &mut self.blocks[l / 64];
        if b.bounds.starts == 0
            && let Some(index) = &mut self.nonempty
        {
            index.set(l / 64, true);
        }
        b.values.insert(b.bounds.rank(l), v);
        b.bounds.starts |= 1 << (l % 64);
        b.bounds.set_end(l, r);
    }

    #[inline]
    fn take(&mut self, l: usize) -> ((usize, usize), V) {
        let b = &mut self.blocks[l / 64];
        let r = b.bounds.end(l);
        b.bounds.remove_end(r);
        b.bounds.starts &= !(1 << (l % 64));
        if b.bounds.starts == 0
            && let Some(index) = &mut self.nonempty
        {
            index.set(l / 64, false);
        }
        ((l, r), b.values.remove(b.bounds.rank(l)))
    }

    #[inline]
    fn update<E, F>(&mut self, (l, r): (usize, usize), value: Option<V>, eq: E, mut f: F)
    where
        V: Clone,
        E: Fn(&V, &V) -> bool,
        F: FnMut((usize, usize), V),
    {
        if l >= r {
            return;
        }
        assert!(r <= self.len);
        let same = |v: &V| value.as_ref().is_some_and(|x| eq(x, v));
        let mut left = None;
        let mut right = r;
        let mut i = l;
        if let Some(j) = self.prev(l) {
            let block = &mut self.blocks[j / 64];
            let end = block.bounds.end(j);
            if end >= l {
                let v = &block.values[block.bounds.rank(j)];
                if same(v) {
                    left = Some(j);
                }
                if end > l {
                    f((l, end.min(r)), v.clone());
                    if left.is_some() && end > r {
                        return;
                    }
                    block.bounds.remove_end(end);
                    block.bounds.set_end(j, l);
                    if end > r {
                        let tail = v.clone();
                        self.put((r, end), tail);
                    }
                    i = end;
                }
            }
        }
        while i < r {
            if !self.is_start(i) {
                let Some(j) = self.next(i) else {
                    break;
                };
                if j >= r {
                    break;
                }
                i = j;
            }
            let block = &mut self.blocks[i / 64];
            if i / 64 == r / 64 && block.bounds.end(i) > r {
                // Moving the start within the block preserves the value's rank.
                let v = block.values[block.bounds.rank(i)].clone();
                block.bounds.starts ^= (1 << (i % 64)) | (1 << (r % 64));
                f((i, r), v);
                break;
            }
            let ((_, end), v) = self.take(i);
            if end > r {
                if same(&v) {
                    right = end;
                } else {
                    self.put((r, end), v.clone());
                }
            }
            f((i, end.min(r)), v);
            i = end;
        }

        if let Some(v) = value {
            if r < self.len && self.is_start(r) && eq(self.entry(r).1, &v) {
                right = self.take(r).0.1;
            }
            if let Some(j) = left {
                let bounds = &mut self.blocks[j / 64].bounds;
                bounds.remove_end(l);
                bounds.set_end(j, right);
            } else {
                self.put((l, right), v);
            }
        }
    }
}

impl<V> Extend<((usize, usize), V)> for DenseRangeMap<V>
where
    V: Clone + Eq,
{
    fn extend<T: IntoIterator<Item = ((usize, usize), V)>>(&mut self, iter: T) {
        for (range, value) in iter {
            self.insert(range, value);
        }
    }
}

impl<V> FromIterator<((usize, usize), V)> for DenseRangeMap<V>
where
    V: Clone + Eq,
{
    /// Uses the greatest right endpoint as the domain length.
    fn from_iter<T: IntoIterator<Item = ((usize, usize), V)>>(iter: T) -> Self {
        let entries: Vec<_> = iter.into_iter().collect();
        let n = entries.iter().map(|((_, r), _)| *r).max().unwrap_or(0);
        let mut map = Self::new(n);
        map.extend(entries);
        map
    }
}

#[derive(Clone, Debug)]
struct Block<V> {
    bounds: Bounds,
    values: Vec<V>,
}

// Intervals in a block are ordered by start. Only the last one can extend
// beyond the block, so all other inclusive last positions fit in one word.
#[derive(Clone, Copy, Debug, Default)]
struct Bounds {
    starts: u64,
    lasts: u64,
    tail: usize,
}

impl Bounds {
    fn ranges(self, block: usize) -> BlockRanges {
        BlockRanges {
            base: block * 64,
            bounds: self,
        }
    }

    fn rank(&self, l: usize) -> usize {
        (self.starts & ((1u64 << (l % 64)) - 1)).count_ones() as usize
    }

    fn end(&self, l: usize) -> usize {
        let mask = self.lasts & (u64::MAX << (l % 64));
        if mask == 0 {
            self.tail
        } else {
            l / 64 * 64 + mask.trailing_zeros() as usize + 1
        }
    }

    fn set_end(&mut self, l: usize, r: usize) {
        if l / 64 == (r - 1) / 64 {
            self.lasts |= 1 << ((r - 1) % 64);
        } else {
            self.tail = r;
        }
    }

    fn remove_end(&mut self, r: usize) {
        if self.tail == r {
            self.tail = 0;
        } else {
            self.lasts &= !(1 << ((r - 1) % 64));
        }
    }
}

struct BlockRanges {
    base: usize,
    bounds: Bounds,
}

impl Iterator for BlockRanges {
    type Item = (usize, usize);

    fn next(&mut self) -> Option<Self::Item> {
        let bits = self.bounds.starts;
        if bits == 0 {
            return None;
        }
        let l = self.base + bits.trailing_zeros() as usize;
        self.bounds.starts = bits & (bits - 1);
        Some((l, self.bounds.end(l)))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let n = self.bounds.starts.count_ones() as usize;
        (n, Some(n))
    }
}

impl DoubleEndedIterator for BlockRanges {
    fn next_back(&mut self) -> Option<Self::Item> {
        let bits = self.bounds.starts;
        if bits == 0 {
            return None;
        }
        let l = self.base + 63 - bits.leading_zeros() as usize;
        self.bounds.starts &= !(1 << (l % 64));
        Some((l, self.bounds.end(l)))
    }
}

impl ExactSizeIterator for BlockRanges {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data_structure::RangeMap;

    #[test]
    fn test_dense_range_map_across_blocks() {
        let entries = [((0, 1), 0), ((63, 65), usize::MAX), ((4096, 262145), 3)];
        let mut map: RangeMap<_, _> = entries.into_iter().collect();
        let mut dense: DenseRangeMap<_> = entries.into_iter().collect();
        for key in [0, 1, 63, 64, 65, 4095, 4096, 262144, 262145, usize::MAX] {
            assert_eq!(dense.contains_key(&key), map.contains_key(&key));
            assert_eq!(dense.get(&key), map.get(&key));
            for accept in [false, true] {
                let mut a = map.clone();
                let mut b = dense.clone();
                assert_eq!(
                    a.pop_left_if(&key, |_, _| accept),
                    b.pop_left_if(&key, |_, _| accept)
                );
                assert_eq!(
                    a.pop_right_if(&key, |_, _| accept),
                    b.pop_right_if(&key, |_, _| accept)
                );
                assert!(a.iter().map(|(&r, v)| (r, v)).eq(b.iter()));
            }
        }
        map.remove((64, 262144));
        dense.remove((64, 262144));
        for (r, v) in map.iter_mut().map(|(&r, v)| (r, v)).chain(dense.iter_mut()) {
            *v ^= r.0;
        }
        for v in map.values_mut().chain(dense.values_mut()) {
            *v += 1;
        }
        assert!(map.keys().copied().rev().eq(dense.keys().rev()));
        assert!(map.values().eq(dense.values()));
        dense.clear();
        assert!(dense.get_left_if(&usize::MAX, |_, _| true).is_none());
        assert!(dense.get_right_if(&0, |_, _| true).is_none());
        assert!(dense.iter().next().is_none());
        dense.insert((0, 262145), 4);
        assert_eq!(dense.get(&262144), Some(&4));
    }
}
