use super::{BucketState, Buckets, RangeBoundsExt, sort_dedup_map};
use std::{
    borrow::Borrow,
    fmt::{self, Debug},
    iter::FusedIterator,
    mem,
    ops::{Bound, RangeBounds},
};

/// A sequence with amortized O(sqrt(N)) insertion/removal and O(log N) indexing.
/// A removal can take O(N) when rebuilding. Prefer this for ordered searches
/// and edits without reversal. Use `SqrtReversibleVec` for range reversal.
#[derive(Clone)]
pub struct SqrtVec<T> {
    // Each last element lives here so ordered searches touch a contiguous
    // slice without requiring T: Clone.
    ends: Vec<T>,
    buckets: Vec<Vec<T>>,
    sizes: Vec<usize>,
    len: usize,
    width: usize,
    shrink_at: usize,
}

impl<T> SqrtVec<T> {
    pub fn new() -> Self {
        Self {
            ends: Vec::new(),
            buckets: Vec::new(),
            sizes: Vec::new(),
            len: 0,
            width: if size_of::<T>() > 8 { 64 } else { 256 },
            shrink_at: 0,
        }
    }
    pub fn len(&self) -> usize {
        self.len
    }
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
    pub fn clear(&mut self) {
        *self = Self::new();
    }

    pub fn get(&self, index: usize) -> Option<&T> {
        if index >= self.len {
            return None;
        }
        self.at(self.locate(index))
    }

    pub fn get_mut(&mut self, index: usize) -> Option<&mut T> {
        if index >= self.len {
            return None;
        }
        self.at_mut(self.locate(index))
    }

    pub fn first(&self) -> Option<&T> {
        self.buckets.first()?.first().or(self.ends.first())
    }
    pub fn last(&self) -> Option<&T> {
        self.ends.last()
    }

    pub fn insert(&mut self, index: usize, value: T) {
        assert!(index <= self.len);
        if index == self.len {
            self.push(value);
        } else {
            let p = self.locate_and_update(index, 1);
            self.insert_in_bucket(p, value);
        }
    }

    pub fn remove(&mut self, index: usize) -> T {
        assert!(index < self.len);
        let p = self.locate_and_update(index, usize::MAX);
        self.remove_from_bucket(p)
    }

    pub fn push(&mut self, value: T) {
        if let Some(bucket) = self.buckets.last_mut()
            && bucket.len() < 2 * self.width - 1
        {
            bucket.push(mem::replace(self.ends.last_mut().unwrap(), value));
        } else {
            let i = self.buckets.len();
            if i != 0 {
                let start = i & (i - 1);
                self.sizes.push(self.len - self.position((start, 0)));
            }
            self.buckets.push(Vec::with_capacity(2 * self.width));
            self.ends.push(value);
            self.update_width();
        }
        self.len += 1;
    }

    pub fn pop(&mut self) -> Option<T> {
        let i = self.buckets.len().checked_sub(1)?;
        Some(self.remove_from_bucket((i, self.buckets[i].len())))
    }

    pub fn iter(&self) -> SqrtIter<'_, T> {
        SqrtIter {
            buckets: &self.buckets,
            ends: &self.ends,
            front: (0, 0),
            back: (self.buckets.len(), 0),
        }
    }

    pub fn iter_mut(&mut self) -> impl DoubleEndedIterator<Item = &mut T> {
        self.buckets
            .iter_mut()
            .zip(&mut self.ends)
            .flat_map(|(b, end)| b.iter_mut().chain(std::iter::once(end)))
    }
}

impl<T> Default for SqrtVec<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> FromIterator<T> for SqrtVec<T> {
    fn from_iter<I>(iter: I) -> Self
    where
        I: IntoIterator<Item = T>,
    {
        let mut seq = Self::new();
        seq.extend(iter);
        seq
    }
}

impl<T> Extend<T> for SqrtVec<T> {
    fn extend<I>(&mut self, iter: I)
    where
        I: IntoIterator<Item = T>,
    {
        let mut iter = iter.into_iter();
        let n = iter.size_hint().0;
        if n >= self.width {
            let root = (self.len + n).isqrt();
            self.width = self.width.max(if size_of::<T>() > 8 {
                96.max(root / 3)
            } else {
                512.max(root * 3 / 4)
            });
            let count = n.div_ceil(self.width);
            self.ends.reserve(count);
            self.buckets.reserve(count);
            for start in (0..n).step_by(self.width) {
                let mut bucket: Vec<_> = iter.by_ref().take(self.width.min(n - start)).collect();
                self.ends.push(bucket.pop().unwrap());
                self.len += bucket.len() + 1;
                self.buckets.push(bucket);
            }
            self.shrink_at = self.shrink_at.max(self.len / 8);
            self.update_width();
            self.reindex();
        }
        for value in iter {
            self.push(value);
        }
    }
}

impl<T> Debug for SqrtVec<T>
where
    T: Debug,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut list = f.debug_list();
        for (bucket, end) in self.buckets.iter().zip(&self.ends) {
            list.entries(bucket).entry(end);
        }
        list.finish()
    }
}

impl<T> PartialEq for SqrtVec<T>
where
    T: PartialEq,
{
    fn eq(&self, other: &Self) -> bool {
        self.len() == other.len() && self.iter().eq(other.iter())
    }
}
impl<T> Eq for SqrtVec<T> where T: Eq {}

impl<T> IntoIterator for SqrtVec<T> {
    type Item = T;
    type IntoIter = SqrtIntoIter<T>;
    fn into_iter(self) -> Self::IntoIter {
        SqrtIntoIter {
            buckets: self.buckets.into_iter().zip(self.ends),
            front: Vec::new().into_iter(),
            back: Vec::new().into_iter(),
            remaining: self.len,
        }
    }
}
impl<'a, T> IntoIterator for &'a SqrtVec<T> {
    type Item = &'a T;
    type IntoIter = SqrtIter<'a, T>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl<T> SqrtVec<T> {
    // The last bucket needs no prefix boundary, so push/pop within it
    // leave the Fenwick tree unchanged.
    fn reindex(&mut self) {
        self.sizes.clear();
        self.sizes.resize(self.buckets.len().saturating_sub(1), 0);
        for i in 0..self.sizes.len() {
            self.sizes[i] += self.buckets[i].len() + 1;
            let size = self.sizes[i];
            if let Some(parent) = self.sizes.get_mut(i | (i + 1)) {
                *parent += size;
            }
        }
    }

    fn update_width(&mut self) {
        // As buckets split, allow finer partitions than at construction.
        // The high water mark bounds sparse buckets under constant-length churn.
        let count = self.buckets.len();
        self.width = self.width.max(count / 9);
        self.shrink_at = self.shrink_at.max(count.saturating_mul(count) / 72);
    }

    fn change_size(&mut self, mut i: usize, delta: usize) {
        while i < self.sizes.len() {
            self.sizes[i] = self.sizes[i].wrapping_add(delta);
            i |= i + 1;
        }
    }

    fn locate(&self, index: usize) -> (usize, usize) {
        Self::search(index, self.sizes.len(), |i, _| self.sizes[i])
    }

    fn locate_and_update(&mut self, index: usize, delta: usize) -> (usize, usize) {
        Self::search(index, self.sizes.len(), |i, offset| {
            // The nodes we do not skip are exactly those containing the edited bucket.
            let size = self.sizes[i];
            self.sizes[i] = size.wrapping_add(if offset < size { delta } else { 0 });
            size
        })
    }

    fn search(
        mut index: usize,
        n: usize,
        mut visit: impl FnMut(usize, usize) -> usize,
    ) -> (usize, usize) {
        let mut i = 0;
        let mut step = (n + 1).next_power_of_two() / 2;
        while step != 0 {
            let next = i + step;
            if next <= n {
                let size = visit(next - 1, index);
                if size <= index {
                    index -= size;
                    i = next;
                }
            }
            step >>= 1;
        }
        (i, index)
    }

    fn position(&self, (mut i, mut j): (usize, usize)) -> usize {
        if i == self.buckets.len() {
            return self.len;
        }
        while i != 0 {
            j += self.sizes[i - 1];
            i &= i - 1;
        }
        j
    }

    fn partition_point(&self, mut before: impl FnMut(&T) -> bool) -> (usize, usize) {
        let i = self.ends.partition_point(&mut before);
        let j = self.buckets.get(i).map_or(0, |b| b.partition_point(before));
        (i, j)
    }

    fn at(&self, (i, j): (usize, usize)) -> Option<&T> {
        self.buckets.get(i)?.get(j).or_else(|| self.ends.get(i))
    }

    fn at_mut(&mut self, (i, j): (usize, usize)) -> Option<&mut T> {
        self.buckets
            .get_mut(i)?
            .get_mut(j)
            .or_else(|| self.ends.get_mut(i))
    }

    fn insert_at(&mut self, p: (usize, usize), value: T) {
        self.change_size(p.0, 1);
        self.insert_in_bucket(p, value);
    }

    fn insert_in_bucket(&mut self, (i, j): (usize, usize), value: T) {
        if i == self.buckets.len() {
            self.push(value);
            return;
        }
        let bucket = &mut self.buckets[i];
        bucket.insert(j, value);
        self.len += 1;
        if bucket.len() >= 2 * self.width {
            let right = bucket.split_off(self.width);
            self.ends.insert(i, bucket.pop().unwrap());
            self.buckets.insert(i + 1, right);
            self.update_width();
            self.reindex();
        }
    }

    fn remove_at(&mut self, p: (usize, usize)) -> T {
        self.change_size(p.0, usize::MAX);
        self.remove_from_bucket(p)
    }

    fn remove_from_bucket(&mut self, (i, j): (usize, usize)) -> T {
        let bucket = &mut self.buckets[i];
        let value = if bucket.is_empty() {
            self.buckets.remove(i);
            if i == self.buckets.len() {
                self.sizes.pop();
            } else {
                self.reindex();
            }
            self.ends.remove(i)
        } else if j == bucket.len() {
            mem::replace(&mut self.ends[i], bucket.pop().unwrap())
        } else {
            bucket.remove(j)
        };
        self.len -= 1;
        if self.len < self.shrink_at {
            *self = mem::take(self).into_iter().collect();
        }
        value
    }

    fn range<Q, R>(&self, range: R, key: impl Fn(&T) -> &Q) -> SqrtIter<'_, T>
    where
        Q: Ord + ?Sized,
        R: RangeBounds<Q>,
    {
        let (front, back) = match (range.start_bound(), range.end_bound()) {
            (Bound::Included(a), Bound::Included(b)) if a == b => self.equal_range(a, key),
            _ => super::bounds(range, self.buckets.len(), |x, inclusive| {
                if inclusive {
                    self.partition_point(|v| key(v) <= x)
                } else {
                    self.partition_point(|v| key(v) < x)
                }
            }),
        };
        SqrtIter {
            buckets: &self.buckets,
            ends: &self.ends,
            front,
            back,
        }
    }

    fn equal_range<Q>(&self, x: &Q, key: impl Fn(&T) -> &Q) -> ((usize, usize), (usize, usize))
    where
        Q: Ord + ?Sized,
    {
        let (i, j) = self.partition_point(|v| key(v) < x);
        let Some(bucket) = self.buckets.get(i) else {
            return ((i, j), (i, j));
        };
        if key(&self.ends[i]) == x {
            return ((i, j), self.partition_point(|v| key(v) <= x));
        }
        let rest = &bucket[j..];
        let count = if rest.get(1).is_some_and(|v| key(v) == x) {
            rest.partition_point(|v| key(v) == x)
        } else {
            usize::from(rest.first().is_some_and(|v| key(v) == x))
        };
        ((i, j), (i, j + count))
    }
}

/// A sequence with amortized O(sqrt(N)) insertion, removal and range reversal.
/// Elements are accessed in logical order without cloning. Use `SqrtVec`
/// for sorted searches and `SqrtFoldVec<M, bool>` for range products.
#[derive(Clone)]
pub struct SqrtReversibleVec<T> {
    inner: Buckets<T, bool>,
}

impl<T> SqrtReversibleVec<T> {
    pub fn new() -> Self {
        Self {
            inner: Buckets::new(),
        }
    }
    pub fn len(&self) -> usize {
        self.inner.len
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    pub fn clear(&mut self) {
        *self = Self::new();
    }

    pub fn get(&self, index: usize) -> Option<&T> {
        if index >= self.len() {
            return None;
        }
        self.inner.at(self.inner.locate(index))
    }

    pub fn get_mut(&mut self, index: usize) -> Option<&mut T> {
        if index >= self.len() {
            return None;
        }
        let (i, j) = self.inner.locate(index);
        let bucket = &mut self.inner.buckets[i];
        let j = if bucket.state {
            bucket.values.len() - 1 - j
        } else {
            j
        };
        Some(&mut bucket.values[j])
    }

    pub fn first(&self) -> Option<&T> {
        self.inner.buckets.first()?.iter().next()
    }
    pub fn last(&self) -> Option<&T> {
        self.inner.buckets.last()?.iter().next_back()
    }

    pub fn insert(&mut self, index: usize, value: T) {
        assert!(index <= self.len());
        self.inner.insert(self.inner.locate(index), value);
    }

    pub fn remove(&mut self, index: usize) -> T {
        assert!(index < self.len());
        self.inner.remove(self.inner.locate(index))
    }

    pub fn push(&mut self, value: T) {
        self.inner.insert((self.inner.buckets.len(), 0), value);
    }

    pub fn pop(&mut self) -> Option<T> {
        let i = self.inner.buckets.len().checked_sub(1)?;
        Some(
            self.inner
                .remove((i, self.inner.buckets[i].values.len() - 1)),
        )
    }

    pub fn reverse<R>(&mut self, range: R)
    where
        R: RangeBounds<usize>,
    {
        let range = range
            .to_range_bounded(0, self.len())
            .expect("invalid range");
        self.inner.reverse(range);
    }
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = &T> {
        self.inner.buckets.iter().flat_map(|b| b.iter())
    }

    pub fn iter_mut(&mut self) -> impl DoubleEndedIterator<Item = &mut T> {
        for bucket in &mut self.inner.buckets {
            bucket.state.push(&mut bucket.values);
        }
        self.inner
            .buckets
            .iter_mut()
            .flat_map(|b| b.values.iter_mut())
    }
}

impl<T> Default for SqrtReversibleVec<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> FromIterator<T> for SqrtReversibleVec<T> {
    fn from_iter<I>(iter: I) -> Self
    where
        I: IntoIterator<Item = T>,
    {
        let values: Vec<_> = iter.into_iter().collect();
        Self {
            inner: Buckets::build(values.len(), values.into_iter()),
        }
    }
}

impl<T> Extend<T> for SqrtReversibleVec<T> {
    fn extend<I>(&mut self, iter: I)
    where
        I: IntoIterator<Item = T>,
    {
        for value in iter {
            self.push(value);
        }
    }
}

#[derive(Debug)]
pub struct SqrtIter<'a, T> {
    buckets: &'a [Vec<T>],
    ends: &'a [T],
    front: (usize, usize),
    back: (usize, usize),
}
impl<T> Clone for SqrtIter<'_, T> {
    fn clone(&self) -> Self {
        Self {
            buckets: self.buckets,
            ends: self.ends,
            front: self.front,
            back: self.back,
        }
    }
}
impl<'a, T> Iterator for SqrtIter<'a, T> {
    type Item = &'a T;
    fn next(&mut self) -> Option<Self::Item> {
        if self.front >= self.back {
            return None;
        }
        let (i, j) = self.front;
        let values = &self.buckets[i];
        if j == values.len() {
            self.front = (i + 1, 0);
            Some(&self.ends[i])
        } else {
            self.front.1 += 1;
            Some(&values[j])
        }
    }

    fn fold<B, F>(mut self, mut init: B, mut f: F) -> B
    where
        F: FnMut(B, Self::Item) -> B,
    {
        while self.front < self.back {
            let (i, j) = self.front;
            if i == self.back.0 {
                return self.buckets[i][j..self.back.1].iter().fold(init, f);
            }
            init = self.buckets[i][j..].iter().fold(init, &mut f);
            init = f(init, &self.ends[i]);
            self.front = (i + 1, 0);
        }
        init
    }
}
impl<T> DoubleEndedIterator for SqrtIter<'_, T> {
    fn next_back(&mut self) -> Option<Self::Item> {
        if self.front >= self.back {
            return None;
        }
        if self.back.1 == 0 {
            self.back.0 -= 1;
            self.back.1 = self.buckets[self.back.0].len();
            return Some(&self.ends[self.back.0]);
        }
        self.back.1 -= 1;
        Some(&self.buckets[self.back.0][self.back.1])
    }

    fn rfold<B, F>(mut self, mut init: B, mut f: F) -> B
    where
        F: FnMut(B, Self::Item) -> B,
    {
        while self.front < self.back {
            if self.back.1 == 0 {
                self.back.0 -= 1;
                self.back.1 = self.buckets[self.back.0].len();
                init = f(init, &self.ends[self.back.0]);
            }
            let (i, j) = self.back;
            let start = if i == self.front.0 { self.front.1 } else { 0 };
            init = self.buckets[i][start..j].iter().rfold(init, &mut f);
            self.back = (i, 0);
        }
        init
    }
}
impl<T> FusedIterator for SqrtIter<'_, T> {}

#[derive(Clone, Debug)]
pub struct SqrtIntoIter<T> {
    buckets: std::iter::Zip<std::vec::IntoIter<Vec<T>>, std::vec::IntoIter<T>>,
    front: std::vec::IntoIter<T>,
    back: std::vec::IntoIter<T>,
    remaining: usize,
}
impl<T> Iterator for SqrtIntoIter<T> {
    type Item = T;
    fn next(&mut self) -> Option<T> {
        let value = loop {
            if let Some(value) = self.front.next() {
                break Some(value);
            }
            if let Some((mut bucket, end)) = self.buckets.next() {
                bucket.push(end);
                self.front = bucket.into_iter();
            } else {
                break self.back.next();
            }
        };
        self.remaining -= usize::from(value.is_some());
        value
    }
    fn size_hint(&self) -> (usize, Option<usize>) {
        (self.remaining, Some(self.remaining))
    }
    fn fold<B, F>(self, init: B, mut f: F) -> B
    where
        F: FnMut(B, Self::Item) -> B,
    {
        let mut acc = self.front.fold(init, &mut f);
        for (bucket, end) in self.buckets {
            acc = bucket.into_iter().fold(acc, &mut f);
            acc = f(acc, end);
        }
        self.back.fold(acc, f)
    }
}
impl<T> DoubleEndedIterator for SqrtIntoIter<T> {
    fn next_back(&mut self) -> Option<T> {
        let value = loop {
            if let Some(value) = self.back.next_back() {
                break Some(value);
            }
            if let Some((mut bucket, end)) = self.buckets.next_back() {
                bucket.push(end);
                self.back = bucket.into_iter();
            } else {
                break self.front.next_back();
            }
        };
        self.remaining -= usize::from(value.is_some());
        value
    }
}
impl<T> ExactSizeIterator for SqrtIntoIter<T> {}
impl<T> FusedIterator for SqrtIntoIter<T> {}

macro_rules! sqrt_set {
    ($name:ident, $doc:literal) => {
        #[doc = $doc]
        #[derive(Clone, Debug, PartialEq, Eq)]
        pub struct $name<T> {
            inner: SqrtVec<T>,
        }
        impl<T> $name<T> {
            pub fn new() -> Self {
                Self {
                    inner: SqrtVec::new(),
                }
            }
            pub fn len(&self) -> usize {
                self.inner.len()
            }
            pub fn is_empty(&self) -> bool {
                self.inner.is_empty()
            }
            pub fn clear(&mut self) {
                self.inner.clear();
            }
            pub fn iter(&self) -> SqrtIter<'_, T> {
                self.inner.iter()
            }
            pub fn first(&self) -> Option<&T> {
                self.inner.first()
            }
            pub fn last(&self) -> Option<&T> {
                self.inner.last()
            }
            pub fn get_at(&self, index: usize) -> Option<&T> {
                self.inner.get(index)
            }
            pub fn remove_at(&mut self, index: usize) -> Option<T> {
                (index < self.len()).then(|| self.inner.remove(index))
            }
            pub fn get<Q>(&self, key: &Q) -> Option<&T>
            where
                T: Borrow<Q>,
                Q: Ord + ?Sized,
            {
                let p = self.inner.partition_point(|v| v.borrow() < key);
                self.inner
                    .at(p)
                    .filter(|v| <T as Borrow<Q>>::borrow(v) == key)
            }
            pub fn contains<Q>(&self, key: &Q) -> bool
            where
                T: Borrow<Q>,
                Q: Ord + ?Sized,
            {
                self.get(key).is_some()
            }
            /// Removes one occurrence and returns whether it was present.
            pub fn remove<Q>(&mut self, key: &Q) -> bool
            where
                T: Borrow<Q>,
                Q: Ord + ?Sized,
            {
                let p = self.inner.partition_point(|v| v.borrow() < key);
                if self.inner.at(p).is_some_and(|v| v.borrow() == key) {
                    self.inner.remove_at(p);
                    true
                } else {
                    false
                }
            }
            /// Counts elements strictly less than `key`.
            pub fn rank<Q>(&self, key: &Q) -> usize
            where
                T: Borrow<Q>,
                Q: Ord + ?Sized,
            {
                self.inner
                    .position(self.inner.partition_point(|v| v.borrow() < key))
            }
            /// Counts elements less than or equal to `key`.
            pub fn rank_le<Q>(&self, key: &Q) -> usize
            where
                T: Borrow<Q>,
                Q: Ord + ?Sized,
            {
                self.inner
                    .position(self.inner.partition_point(|v| v.borrow() <= key))
            }
            pub fn range<Q, R>(&self, range: R) -> SqrtIter<'_, T>
            where
                T: Borrow<Q>,
                Q: Ord + ?Sized,
                R: RangeBounds<Q>,
            {
                self.inner.range(range, |v| v.borrow())
            }
        }
        impl<T> Default for $name<T> {
            fn default() -> Self {
                Self::new()
            }
        }
        impl<T> Extend<T> for $name<T>
        where
            T: Ord,
        {
            fn extend<I>(&mut self, iter: I)
            where
                I: IntoIterator<Item = T>,
            {
                for value in iter {
                    self.insert(value);
                }
            }
        }
        impl<T> IntoIterator for $name<T> {
            type Item = T;
            type IntoIter = SqrtIntoIter<T>;
            fn into_iter(self) -> Self::IntoIter {
                self.inner.into_iter()
            }
        }
        impl<'a, T> IntoIterator for &'a $name<T> {
            type Item = &'a T;
            type IntoIter = SqrtIter<'a, T>;
            fn into_iter(self) -> Self::IntoIter {
                self.iter()
            }
        }
    };
}

sqrt_set!(
    SqrtSet,
    "An ordered set with O(log N) key lookup, rank and indexing and amortized O(sqrt(N)) updates."
);
sqrt_set!(
    SqrtMultiset,
    "An ordered multiset. Length, rank and indexing count duplicate elements. Complexity matches `SqrtSet`."
);

impl<T> SqrtSet<T> {
    pub fn insert(&mut self, value: T) -> bool
    where
        T: Ord,
    {
        let p = self.inner.partition_point(|v| v < &value);
        if self.inner.at(p) == Some(&value) {
            return false;
        }
        self.inner.insert_at(p, value);
        true
    }
}
impl<T> FromIterator<T> for SqrtSet<T>
where
    T: Ord,
{
    fn from_iter<I>(iter: I) -> Self
    where
        I: IntoIterator<Item = T>,
    {
        let mut values: Vec<_> = iter.into_iter().collect();
        values.sort_unstable();
        values.dedup();
        Self {
            inner: values.into_iter().collect(),
        }
    }
}
impl<T> SqrtMultiset<T> {
    pub fn insert(&mut self, value: T)
    where
        T: Ord,
    {
        let p = self.inner.partition_point(|v| v <= &value);
        self.inner.insert_at(p, value);
    }
    pub fn count<Q>(&self, key: &Q) -> usize
    where
        T: Borrow<Q>,
        Q: Ord + ?Sized,
    {
        let (front, back) = self.inner.equal_range(key, T::borrow);
        if front.0 == back.0 {
            back.1 - front.1
        } else {
            self.inner.position(back) - self.inner.position(front)
        }
    }
}
impl<T> FromIterator<T> for SqrtMultiset<T>
where
    T: Ord,
{
    fn from_iter<I>(iter: I) -> Self
    where
        I: IntoIterator<Item = T>,
    {
        let mut values: Vec<_> = iter.into_iter().collect();
        values.sort_unstable();
        Self {
            inner: values.into_iter().collect(),
        }
    }
}

/// An ordered map with O(log N) key lookup and amortized O(sqrt(N)) updates.
/// Rank and indexing take O(log N).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SqrtMap<K, V> {
    inner: SqrtVec<(K, V)>,
}

impl<K, V> SqrtMap<K, V> {
    pub fn new() -> Self {
        Self {
            inner: SqrtVec::new(),
        }
    }
    pub fn len(&self) -> usize {
        self.inner.len()
    }
    pub fn is_empty(&self) -> bool {
        self.inner.is_empty()
    }
    pub fn clear(&mut self) {
        self.inner.clear();
    }
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = (&K, &V)> {
        self.inner.iter().map(|(k, v)| (k, v))
    }
    pub fn iter_mut(&mut self) -> impl DoubleEndedIterator<Item = (&K, &mut V)> {
        self.inner.iter_mut().map(|(k, v)| (&*k, v))
    }
    pub fn get_key_value_at(&self, index: usize) -> Option<(&K, &V)> {
        self.inner.get(index).map(|(k, v)| (k, v))
    }
    pub fn remove_at(&mut self, index: usize) -> Option<(K, V)> {
        (index < self.len()).then(|| self.inner.remove(index))
    }
    pub fn first_key_value(&self) -> Option<(&K, &V)> {
        self.inner.first().map(|(k, v)| (k, v))
    }
    pub fn last_key_value(&self) -> Option<(&K, &V)> {
        self.inner.last().map(|(k, v)| (k, v))
    }

    pub fn get<Q>(&self, key: &Q) -> Option<&V>
    where
        K: Borrow<Q>,
        Q: Ord + ?Sized,
    {
        self.get_key_value(key).map(|(_, v)| v)
    }

    pub fn get_key_value<Q>(&self, key: &Q) -> Option<(&K, &V)>
    where
        K: Borrow<Q>,
        Q: Ord + ?Sized,
    {
        let p = self.inner.partition_point(|(k, _)| k.borrow() < key);
        self.inner
            .at(p)
            .filter(|(k, _)| k.borrow() == key)
            .map(|(k, v)| (k, v))
    }

    pub fn get_mut<Q>(&mut self, key: &Q) -> Option<&mut V>
    where
        K: Borrow<Q>,
        Q: Ord + ?Sized,
    {
        let p = self.inner.partition_point(|(k, _)| k.borrow() < key);
        let (k, v) = self.inner.at_mut(p)?;
        (<K as Borrow<Q>>::borrow(k) == key).then_some(v)
    }

    pub fn contains_key<Q>(&self, key: &Q) -> bool
    where
        K: Borrow<Q>,
        Q: Ord + ?Sized,
    {
        self.get(key).is_some()
    }

    pub fn insert(&mut self, key: K, value: V) -> Option<V>
    where
        K: Ord,
    {
        let p = self.inner.partition_point(|(k, _)| k < &key);
        if let Some((k, v)) = self.inner.at_mut(p)
            && *k == key
        {
            return Some(mem::replace(v, value));
        }
        self.inner.insert_at(p, (key, value));
        None
    }

    pub fn remove<Q>(&mut self, key: &Q) -> Option<V>
    where
        K: Borrow<Q>,
        Q: Ord + ?Sized,
    {
        self.remove_entry(key).map(|(_, v)| v)
    }

    pub fn remove_entry<Q>(&mut self, key: &Q) -> Option<(K, V)>
    where
        K: Borrow<Q>,
        Q: Ord + ?Sized,
    {
        let p = self.inner.partition_point(|(k, _)| k.borrow() < key);
        self.inner.at(p).filter(|(k, _)| k.borrow() == key)?;
        Some(self.inner.remove_at(p))
    }

    /// Counts keys strictly less than `key`.
    pub fn rank<Q>(&self, key: &Q) -> usize
    where
        K: Borrow<Q>,
        Q: Ord + ?Sized,
    {
        self.inner
            .position(self.inner.partition_point(|(k, _)| k.borrow() < key))
    }

    /// Counts keys less than or equal to `key`.
    pub fn rank_le<Q>(&self, key: &Q) -> usize
    where
        K: Borrow<Q>,
        Q: Ord + ?Sized,
    {
        self.inner
            .position(self.inner.partition_point(|(k, _)| k.borrow() <= key))
    }

    pub fn range<Q, R>(&self, range: R) -> impl DoubleEndedIterator<Item = (&K, &V)>
    where
        K: Borrow<Q>,
        Q: Ord + ?Sized,
        R: RangeBounds<Q>,
    {
        self.inner
            .range(range, |(k, _)| k.borrow())
            .map(|(k, v)| (k, v))
    }
}
impl<K, V> Default for SqrtMap<K, V> {
    fn default() -> Self {
        Self::new()
    }
}
impl<K, V> FromIterator<(K, V)> for SqrtMap<K, V>
where
    K: Ord,
{
    fn from_iter<I>(iter: I) -> Self
    where
        I: IntoIterator<Item = (K, V)>,
    {
        let mut values: Vec<_> = iter.into_iter().collect();
        sort_dedup_map(&mut values);
        Self {
            inner: values.into_iter().collect(),
        }
    }
}
impl<K, V> Extend<(K, V)> for SqrtMap<K, V>
where
    K: Ord,
{
    fn extend<I>(&mut self, iter: I)
    where
        I: IntoIterator<Item = (K, V)>,
    {
        for (k, v) in iter {
            self.insert(k, v);
        }
    }
}
impl<K, V> IntoIterator for SqrtMap<K, V> {
    type Item = (K, V);
    type IntoIter = SqrtIntoIter<(K, V)>;
    fn into_iter(self) -> Self::IntoIter {
        self.inner.into_iter()
    }
}

#[cfg(test)]
mod tests {
    use super::super::{SqrtFoldMap, SqrtFoldVec};
    use super::*;
    use crate::{
        algebra::{AdditiveOperation, ConcatenateOperation, EmptyActLazy},
        tools::{Xorshift, testutil::sequence_cases},
    };
    use std::{
        collections::{BTreeMap, BTreeSet, VecDeque},
        ops::Bound,
    };

    fn check_buckets<T>(tree: &SqrtVec<T>) {
        assert!(tree.shrink_at <= tree.len().max(tree.buckets.len().pow(2) / 72));
        assert_eq!(tree.ends.len(), tree.buckets.len());
        assert_eq!(tree.sizes.len(), tree.buckets.len().saturating_sub(1));
        let mut prefix = 0;
        for (i, b) in tree.buckets.iter().enumerate() {
            assert!(b.len() < 2 * tree.width);
            assert_eq!(tree.position((i, 0)), prefix);
            assert_eq!(tree.locate(prefix), (i, 0));
            assert_eq!(tree.locate(prefix + b.len()), (i, b.len()));
            prefix += b.len() + 1;
        }
        assert_eq!(tree.len(), prefix);
    }

    #[test]
    fn sets() {
        let mut rng = Xorshift::default();
        let cases: Vec<_> = sequence_cases(&mut rng, -256i64..=256, 0..=256).collect();
        for mut values in cases {
            let mut set: SqrtSet<_> = values.iter().copied().collect();
            let mut expected: BTreeSet<_> = values.iter().copied().collect();
            let mut multi: SqrtMultiset<_> = values.iter().copied().collect();
            values.sort_unstable();
            for step in 0..256 {
                let x = if step == 0 {
                    i64::MIN
                } else if step == 1 {
                    i64::MAX
                } else {
                    rng.random(-256..=256)
                };
                match rng.random(0..4) {
                    0 | 1 => {
                        assert_eq!(set.insert(x), expected.insert(x));
                        multi.insert(x);
                        values.push(x);
                        values.sort_unstable();
                    }
                    2 => {
                        assert_eq!(set.remove(&x), expected.remove(&x));
                        let pos = values.iter().position(|v| *v == x);
                        assert_eq!(multi.remove(&x), pos.is_some());
                        if let Some(i) = pos {
                            values.remove(i);
                        }
                    }
                    _ => {
                        let i = rng.random(0..=set.len());
                        let x = expected.iter().nth(i).copied();
                        assert_eq!(set.remove_at(i), x);
                        if let Some(x) = x {
                            expected.remove(&x);
                        }
                        let i = rng.random(0..=values.len());
                        assert_eq!(
                            multi.remove_at(i),
                            (i < values.len()).then(|| values.remove(i))
                        );
                    }
                }
                assert_eq!(
                    set.iter().copied().collect::<Vec<_>>(),
                    expected.iter().copied().collect::<Vec<_>>()
                );
                assert_eq!(multi.iter().copied().collect::<Vec<_>>(), values);
                assert_eq!(set.get(&x).copied(), expected.get(&x).copied());
                assert_eq!(set.contains(&x), expected.contains(&x));
                assert_eq!(multi.contains(&x), values.contains(&x));
                assert_eq!(set.rank(&x), expected.iter().filter(|&&v| v < x).count());
                assert_eq!(
                    set.rank_le(&x),
                    expected.iter().filter(|&&v| v <= x).count()
                );
                assert_eq!(multi.rank(&x), values.iter().filter(|&&v| v < x).count());
                assert_eq!(
                    multi.rank_le(&x),
                    values.iter().filter(|&&v| v <= x).count()
                );
                assert_eq!(multi.count(&x), values.iter().filter(|&&v| v == x).count());
                let i = rng.random(0..=values.len());
                assert_eq!(multi.get_at(i), values.get(i));
                assert_eq!(set.get_at(i), expected.iter().nth(i));
                let y = rng.random(-256..=256);
                let (lo, hi) = (x.min(y), x.max(y));
                let start = match step % 3 {
                    0 => Bound::Included(lo),
                    1 => Bound::Excluded(lo),
                    _ => Bound::Unbounded,
                };
                let end = match step / 3 % 3 {
                    0 => Bound::Included(hi),
                    1 if lo != hi => Bound::Excluded(hi),
                    _ => Bound::Unbounded,
                };
                assert_eq!(
                    set.range((start, end)).collect::<Vec<_>>(),
                    expected.range((start, end)).collect::<Vec<_>>()
                );
                let mut iter = multi.range((start, end));
                let mut range: VecDeque<_> =
                    values.iter().filter(|v| (start, end).contains(v)).collect();
                for _ in 0..rng.random(0..=range.len()) {
                    if rng.random(0..2) == 0 {
                        assert_eq!(iter.next(), range.pop_front());
                    } else {
                        assert_eq!(iter.next_back(), range.pop_back());
                    }
                }
                assert_eq!(
                    iter.clone().fold(Vec::new(), |mut values, x| {
                        values.push(x);
                        values
                    }),
                    range.iter().copied().collect::<Vec<_>>()
                );
                assert_eq!(
                    iter.clone().rfold(Vec::new(), |mut values, x| {
                        values.push(x);
                        values
                    }),
                    range.iter().rev().copied().collect::<Vec<_>>()
                );
                while !range.is_empty() {
                    if rng.random(0..2) == 0 {
                        assert_eq!(iter.next(), range.pop_front());
                    } else {
                        assert_eq!(iter.next_back(), range.pop_back());
                    }
                }
                assert_eq!(iter.next(), None);
                assert_eq!(iter.next_back(), None);
                check_buckets(&set.inner);
                check_buckets(&multi.inner);
            }
            assert_eq!(set.first(), expected.first());
            assert_eq!(set.last(), expected.last());
            assert_eq!(multi.first(), values.first());
            assert_eq!(multi.last(), values.last());
            assert_eq!(multi, values.iter().copied().collect());
            assert_eq!(
                multi.into_iter().rev().collect::<Vec<_>>(),
                values.into_iter().rev().collect::<Vec<_>>()
            );
            set.clear();
            assert!(set.is_empty());
        }
        let mut strings: SqrtSet<_> = ["b".to_owned(), "a".to_owned()].into_iter().collect();
        assert!(strings.contains("b"));
        assert!(strings.remove("a"));
        assert_eq!(
            strings
                .range::<str, _>((Bound::Included("a"), Bound::Unbounded))
                .next()
                .map(String::as_str),
            Some("b")
        );
    }

    #[test]
    fn map() {
        let mut rng = Xorshift::default();
        let cases: Vec<_> = sequence_cases(&mut rng, -128i64..=128, 0..=256).collect();
        for values in cases {
            let mut map: SqrtMap<_, _> = values.iter().copied().zip(0i64..).collect();
            let mut folded: SqrtFoldMap<_, ConcatenateOperation<i64>> = values
                .iter()
                .copied()
                .zip(0i64..)
                .map(|(k, v)| (k, vec![v]))
                .collect();
            let mut expected: BTreeMap<_, _> = values.into_iter().zip(0i64..).collect();
            for step in 0..512 {
                let key = rng.random(-256..=256);
                match rng.random(0..5) {
                    0 | 1 => {
                        let old = expected.insert(key, step);
                        assert_eq!(map.insert(key, step), old);
                        assert_eq!(folded.insert(key, vec![step]), old.map(|v| vec![v]));
                    }
                    2 => {
                        let old = expected.remove(&key);
                        assert_eq!(map.remove(&key), old);
                        assert_eq!(folded.remove(&key), old.map(|v| vec![v]));
                    }
                    3 => {
                        let i = rng.random(0..=map.len());
                        let entry = expected.iter().nth(i).map(|(&k, &v)| (k, v));
                        assert_eq!(map.remove_at(i), entry);
                        assert_eq!(folded.remove_at(i), entry.map(|(k, v)| (k, vec![v])));
                        if let Some((k, _)) = entry {
                            expected.remove(&k);
                        }
                    }
                    _ => {
                        assert_eq!(
                            folded.modify(&key, |v| vec![v[0] + 1]),
                            expected.contains_key(&key)
                        );
                        if let Some(v) = map.get_mut(&key) {
                            *v += 1;
                        }
                        if let Some(v) = expected.get_mut(&key) {
                            *v += 1;
                        }
                    }
                }
                assert_eq!(map.len(), expected.len());
                assert!(map.iter().eq(expected.iter()));
                assert_eq!(map.get(&key), expected.get(&key));
                assert_eq!(folded.get(&key).map(|v| &v[0]), expected.get(&key));
                assert_eq!(map.contains_key(&key), expected.contains_key(&key));
                assert_eq!(map.rank(&key), expected.range(..key).count());
                assert_eq!(map.rank_le(&key), expected.range(..=key).count());
                assert_eq!(folded.rank(&key), map.rank(&key));
                assert_eq!(folded.rank_le(&key), map.rank_le(&key));
                assert_eq!(
                    folded.fold(..=key),
                    expected.range(..=key).map(|(_, &v)| v).collect::<Vec<_>>()
                );
                let i = rng.random(0..=map.len());
                assert_eq!(map.get_key_value_at(i), expected.iter().nth(i));
                assert_eq!(
                    folded.get_key_value_at(i).map(|(k, v)| (k, &v[0])),
                    expected.iter().nth(i)
                );
                assert!(map.range(..=key).rev().eq(expected.range(..=key).rev()));
                assert!(map.range(key..).eq(expected.range(key..)));
                assert!(map.range(key..=key).eq(expected.range(key..=key)));
                check_buckets(&map.inner);
            }
            assert!(folded.iter().map(|(k, v)| (k, &v[0])).eq(expected.iter()));
            for (_, v) in map.iter_mut() {
                *v += 1;
            }
            for v in expected.values_mut() {
                *v += 1;
            }
            assert_eq!(map.first_key_value(), expected.first_key_value());
            assert_eq!(map.last_key_value(), expected.last_key_value());
            assert_eq!(map, expected.clone().into_iter().collect());
            assert!(map.into_iter().eq(expected));
        }
        struct Value(i32);
        let mut map = SqrtMap::new();
        assert!(map.insert("key".to_owned(), Value(1)).is_none());
        map.get_mut("key").unwrap().0 += 1;
        assert_eq!(map.remove("key").unwrap().0, 2);
    }

    #[test]
    fn sequence() {
        let mut rng = Xorshift::default();
        let cases: Vec<_> = sequence_cases(&mut rng, -256i64..=256, 0..=1025).collect();
        for mut values in cases {
            let mut seq: SqrtVec<_> = values.iter().copied().collect();
            let mut folded: SqrtFoldVec<EmptyActLazy<ConcatenateOperation<i64>>> =
                values.iter().map(|&v| vec![v]).collect();
            for _ in 0..512 {
                let i = rng.random(0..=values.len());
                let x = rng.random(-256..=256);
                match rng.random(0..5) {
                    0 => {
                        seq.insert(i, x);
                        folded.insert(i, vec![x]);
                        values.insert(i, x);
                    }
                    1 if i < values.len() => {
                        let old = values.remove(i);
                        assert_eq!(seq.remove(i), old);
                        assert_eq!(folded.remove(i), [old]);
                    }
                    2 => {
                        seq.push(x);
                        folded.push(vec![x]);
                        values.push(x);
                    }
                    3 => {
                        let old = values.pop();
                        assert_eq!(seq.pop(), old);
                        assert_eq!(folded.pop(), old.map(|v| vec![v]));
                    }
                    _ => {
                        assert_eq!(seq.get(i), values.get(i));
                        assert_eq!(folded.get(i).map(|v| &v[0]), values.get(i));
                        if let Some(v) = seq.get_mut(i) {
                            *v = x;
                        }
                        if let Some(v) = values.get_mut(i) {
                            *v = x;
                            folded.modify(i, |_| vec![x]);
                        }
                    }
                }
                assert_eq!(seq.len(), values.len());
                assert!(seq.iter().eq(values.iter()));
                let l = i.min(values.len());
                let r = rng.random(l..=values.len());
                assert_eq!(folded.fold(l..r), values[l..r]);
                check_buckets(&seq);
            }
            assert!(folded.iter().map(|v| &v[0]).eq(values.iter()));
            for x in seq.iter_mut() {
                *x += 1;
            }
            for x in &mut values {
                *x += 1;
            }
            let k = rng.random(0..=values.len());
            let j = rng.random(k..=values.len());
            let mut other: SqrtVec<_> = values[..k].iter().copied().collect();
            other.extend(
                values[k..j]
                    .iter()
                    .chain(values[j..].iter().filter(|_| true))
                    .copied(),
            );
            check_buckets(&other);
            assert_eq!(seq, other);
            assert_eq!(format!("{seq:?}"), format!("{values:?}"));
            let mut iter = seq.into_iter();
            let mut expected = VecDeque::from(values);
            for _ in 0..rng.random(0..=expected.len()) {
                if rng.random(0..2) == 0 {
                    assert_eq!(iter.next(), expected.pop_front());
                } else {
                    assert_eq!(iter.next_back(), expected.pop_back());
                }
            }
            assert!(
                iter.clone()
                    .fold(Vec::new(), |mut rest, x| {
                        rest.push(x);
                        rest
                    })
                    .iter()
                    .eq(&expected)
            );
            while !expected.is_empty() {
                assert_eq!(iter.len(), expected.len());
                if rng.random(0..2) == 0 {
                    assert_eq!(iter.next(), expected.pop_front());
                } else {
                    assert_eq!(iter.next_back(), expected.pop_back());
                }
            }
            assert_eq!(iter.next(), None);
            assert_eq!(iter.next_back(), None);
        }
        // Retain sparse buckets while transferring elements to the tail at constant length.
        let mut seq: SqrtVec<_> = (0..2048).collect();
        let mut expected: Vec<_> = (0..2048).collect();
        for x in 0..4096 {
            let mut index = 0;
            for bucket in &seq.buckets {
                if !bucket.is_empty() {
                    break;
                }
                index += 1;
            }
            assert_eq!(seq.remove(index), expected.remove(index));
            seq.push(x);
            expected.push(x);
            assert_eq!(seq.first(), expected.first());
            assert!(seq.iter().eq(expected.iter()));
            check_buckets(&seq);
        }
        while let Some(x) = expected.pop() {
            assert_eq!(seq.pop(), Some(x));
            check_buckets(&seq);
        }
        struct Value;
        let mut seq = SqrtVec::new();
        seq.push(Value);
        seq.insert(0, Value);
        seq.remove(1);
        assert!(seq.get_mut(0).is_some());
        assert_eq!(seq.iter().clone().count(), 1);
    }

    #[test]
    fn ordered_bucket_edits() {
        let mut rng = Xorshift::default();
        for n in [255 * 512, 256 * 512, 256 * 512 + 1] {
            let mut set: SqrtSet<_> = (0..n).collect();
            check_buckets(&set.inner);
            let width = set.inner.width;
            for x in (1..=2 * width + 1).rev() {
                assert!(set.insert(-(x as i32)));
                check_buckets(&set.inner);
            }
            let first = set.first().copied().unwrap();
            for i in 0..set.len() {
                let x = first + i as i32;
                assert_eq!(set.get_at(i), Some(&x));
                assert_eq!(set.rank(&x), i);
            }
            for i in (0..n).rev() {
                if i % 16 != 0 {
                    assert!(set.remove(&i));
                }
            }
            check_buckets(&set.inner);
            assert!(set.iter().copied().eq((first..0).chain((0..n).step_by(16))));
            let mut range = set.range(16..n - 1);
            let mut expected = (16..n - 1).step_by(16).rev();
            for _ in 0..width {
                assert_eq!(range.next_back().copied(), expected.next());
            }
            range.rfold((), |(), &x| assert_eq!(expected.next(), Some(x)));
            assert_eq!(expected.next(), None);
            let mut multi: SqrtMultiset<_> = (0..n).map(|i| i / 1024).collect();
            for key in 0..n / 1024 {
                assert_eq!(multi.count(&key), 1024);
                let count = rng.random(0..=1024);
                for _ in 0..count {
                    assert!(multi.remove(&key));
                }
                assert_eq!(multi.count(&key), 1024 - count);
                assert_eq!(multi.range(key..=key).count(), 1024 - count);
            }
            check_buckets(&multi.inner);
        }
    }

    #[test]
    fn sorted_prefix_fold() {
        let mut rng = Xorshift::default();
        let mut values = vec![];
        let mut seq = SqrtFoldVec::<EmptyActLazy<AdditiveOperation<i64>>>::default();
        for i in 0..32768 {
            let x = match i % 8 {
                0 => -4096,
                1 => 4096,
                _ => rng.random(-64..=64),
            };
            let p = seq.partition_point(|&y| y < x);
            assert_eq!(p, values.partition_point(|&y| y < x));
            if i % 3 == 0 && values.get(p) == Some(&x) {
                assert_eq!(seq.remove(p), values.remove(p));
            } else {
                seq.insert(p, x);
                values.insert(p, x);
            }
            let k = rng.random(0..=values.len());
            assert_eq!(seq.fold(..k), values[..k].iter().sum::<i64>());
        }
    }
}
