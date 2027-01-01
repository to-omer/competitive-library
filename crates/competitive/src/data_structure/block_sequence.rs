use super::{AbelianGroup, AdditiveOperation, RangeBoundsExt};
use std::{
    marker::PhantomData,
    ops::{Range, RangeBounds},
};

/// A sequence for frequent reversals and commutative range products
/// with exact subtraction. Use an `AbelianGroup` for plain products.
/// For example, use `AdditiveOperation<i64>` to sum `u32` values or
/// `BitXorOperation<u64>` for XOR. `DaryAffineSumKernel` supports
/// affine maps and sums over `MInt998244353`. Iteration and point access
/// return decoded values by value. Choose `8 <= B < 2^30` and `n < 2^31 - 1`.
///
/// Edits, folds and searches take amortized O(B + n/B) for constant-time
/// arithmetic. Storage is linear in the peak length. Prefer an implicit tree
/// for logarithmic searches. Use `ImplicitAvlTree` for minima, maxima,
/// other total actions or noncommutative products and `ImplicitSplayTree`
/// for splits.
pub struct BlockSequence<T, K = AdditiveOperation<T>, const B: usize = 768>
where
    K: BlockSequenceKernel<T>,
{
    // Block i starts at offsets[i]. A complemented slot runs backwards.
    offsets: Vec<u32>,
    slots: Vec<u32>,
    data: Vec<K::Value>,
    free: Vec<usize>,
    sums: Vec<K::Summary>,
    tags: Vec<K::Tag>,
    pending: Vec<(u32, u32, K::Action)>,
    // Charge one full materialization to a block count of reversals.
    reversals_left: usize,
    marker: PhantomData<fn() -> T>,
}

/// The sequence detects CPU features before calling a kernel and passes
/// this token to it for safe dispatch.
#[derive(Clone, Copy)]
pub struct BlockSequenceBackend {
    avx2: bool,
    avx512f: bool,
}

impl BlockSequenceBackend {
    #[inline]
    pub fn avx2(self) -> bool {
        self.avx2
    }

    #[inline]
    pub fn avx512f(self) -> bool {
        self.avx512f
    }

    #[inline]
    pub fn detect() -> Self {
        #[cfg(target_arch = "x86_64")]
        return Self {
            avx2: is_x86_feature_detected!("avx2"),
            avx512f: is_x86_feature_detected!("avx512f"),
        };
        #[cfg(not(target_arch = "x86_64"))]
        Self {
            avx2: false,
            avx512f: false,
        }
    }
}

/// Encodes a commutative group reduction. Subtraction need only be defined
/// when the subtrahend represents a subset of the elements of the minuend.
/// The tag acts on individual values and distributes over sums.
/// Use exact arithmetic. Subtraction updates cached sums, so rounding errors
/// would accumulate. For addition, every subset sum must fit in the accumulator.
pub trait BlockSequenceKernel<T> {
    type Value: Copy;
    type Summary: Copy;
    type Output;
    type Tag: Copy + PartialEq;
    type Action: Copy;
    fn encode(x: T) -> Self::Value;
    fn decode(x: Self::Value) -> T;
    fn finish(sum: Self::Summary) -> Self::Output;
    fn sum(values: &[Self::Value]) -> Self::Summary;
    fn sum_blocks(sums: &[Self::Summary]) -> Self::Summary;
    fn combine(left: Self::Summary, right: Self::Summary) -> Self::Summary;
    fn sub(a: Self::Summary, b: Self::Summary) -> Self::Summary;
    fn tag_unit() -> Self::Tag;
    fn map(sum: Self::Summary, tag: Self::Tag, len: usize) -> Self::Summary;
    fn apply(values: &mut [Self::Value], tag: Self::Tag, backend: BlockSequenceBackend);

    fn prepare(action: Self::Action) -> Self::Tag;
    fn compose(old: Self::Tag, later: Self::Tag) -> Self::Tag;
    /// Maps each block and composes its tag. The length of block `i` is
    /// `offsets[i + 1] - offsets[i]`; `offsets` has one extra entry.
    #[inline]
    fn update_blocks(
        sums: &mut [Self::Summary],
        tags: &mut [Self::Tag],
        offsets: &[u32],
        tag: Self::Tag,
        _backend: BlockSequenceBackend,
    ) {
        for (i, sum) in sums.iter_mut().enumerate() {
            *sum = Self::map(*sum, tag, (offsets[i + 1] - offsets[i]) as usize);
            tags[i] = Self::compose(tags[i], tag);
        }
    }

    /// Applies a long run of updates to all values, if the kernel has a
    /// faster way than updating blocks.
    fn update_values(
        _values: impl ExactSizeIterator<Item = T>,
        _updates: &[(u32, u32, Self::Action)],
    ) -> Option<Vec<T>> {
        None
    }
}

impl<T, M> BlockSequenceKernel<T> for M
where
    M: AbelianGroup,
    M::T: Copy,
    T: Copy + Into<M::T>,
{
    type Value = T;
    type Summary = M::T;
    type Output = M::T;
    type Tag = ();
    type Action = ();
    fn encode(x: T) -> T {
        x
    }

    #[inline]
    fn decode(x: T) -> T {
        x
    }

    #[inline]
    fn finish(sum: M::T) -> M::T {
        sum
    }

    #[inline]
    fn sum(values: &[T]) -> M::T {
        values
            .iter()
            .fold(M::unit(), |a, &x| M::operate(&a, &x.into()))
    }

    #[inline]
    fn sum_blocks(sums: &[M::T]) -> M::T {
        sums.iter().fold(M::unit(), |a, x| M::operate(&a, x))
    }

    #[inline]
    fn combine(left: M::T, right: M::T) -> M::T {
        M::operate(&left, &right)
    }

    #[inline]
    fn sub(a: M::T, b: M::T) -> M::T {
        M::rinv_operate(&a, &b)
    }

    #[inline]
    fn tag_unit() {}

    #[inline]
    fn map(sum: M::T, _: (), _: usize) -> M::T {
        sum
    }

    #[inline]
    fn apply(_: &mut [T], _: (), _: BlockSequenceBackend) {}
    fn prepare(_: ()) {}
    #[inline]
    fn compose(_: (), _: ()) {}
}

impl<T, K, const B: usize> Default for BlockSequence<T, K, B>
where
    K: BlockSequenceKernel<T>,
{
    fn default() -> Self {
        Self::new()
    }
}

impl<T, K, const B: usize> FromIterator<T> for BlockSequence<T, K, B>
where
    K: BlockSequenceKernel<T>,
{
    fn from_iter<I>(iter: I) -> Self
    where
        I: IntoIterator<Item = T>,
    {
        let mut seq = Self::new();
        seq.extend(iter);
        seq
    }
}

impl<T, K, const B: usize> Extend<T> for BlockSequence<T, K, B>
where
    K: BlockSequenceKernel<T>,
{
    fn extend<I>(&mut self, iter: I)
    where
        I: IntoIterator<Item = T>,
    {
        let backend = BlockSequenceBackend::detect();
        if !self.is_empty() {
            self.flush(backend);
            for value in iter {
                self.insert_inner(backend, self.len(), value)
            }
            return;
        }
        self.build(backend, iter);
    }
}

impl<T, K, const B: usize> BlockSequence<T, K, B>
where
    K: BlockSequenceKernel<T>,
{
    pub fn new() -> Self {
        Self::with_capacity(0)
    }

    /// Reserves space to build a sequence of `capacity` elements with `extend`.
    pub fn with_capacity(capacity: usize) -> Self {
        assert!((8..=i32::MAX as usize / 2).contains(&B));
        assert!(capacity < i32::MAX as usize);
        let blocks = capacity.div_ceil(B);
        let storage = if blocks <= 1 {
            capacity
        } else {
            blocks * Self::STRIDE
        };
        Self {
            offsets: Vec::with_capacity(blocks + usize::from(blocks != 0)),
            slots: Vec::with_capacity(blocks),
            data: Vec::with_capacity(storage),
            free: Vec::new(),
            sums: Vec::with_capacity(blocks),
            tags: Vec::with_capacity(blocks),
            pending: Vec::new(),
            reversals_left: 0,
            marker: PhantomData,
        }
    }

    pub fn len(&self) -> usize {
        self.offsets.last().copied().unwrap_or_default() as usize
    }

    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    pub fn clear(&mut self) {
        *self = Self::new()
    }

    pub fn get(&mut self, index: usize) -> Option<T> {
        if index >= self.len() {
            return None;
        }
        let backend = BlockSequenceBackend::detect();
        self.flush(backend);
        let i = self.bounds(index, index + 1).0;
        self.expose(backend, i);
        Some(K::decode(self.data[self.position(i, index, 1)]))
    }

    pub fn modify<F>(&mut self, index: usize, f: F)
    where
        F: FnOnce(&T) -> T,
    {
        assert!(index < self.len());
        let backend = BlockSequenceBackend::detect();
        self.flush(backend);
        let i = self.bounds(index, index + 1).0;
        self.expose(backend, i);
        let at = self.position(i, index, 1);
        let x = K::encode(f(&K::decode(self.data[at])));
        self.sums[i] = K::combine(
            K::sub(self.sums[i], K::sum(&self.data[at..=at])),
            K::sum(&[x]),
        );
        self.data[at] = x
    }

    pub fn iter(&mut self) -> impl DoubleEndedIterator<Item = T> {
        let backend = BlockSequenceBackend::detect();
        self.flush(backend);
        self.iter_inner(backend)
    }

    pub fn insert(&mut self, index: usize, value: T) {
        assert!(index <= self.len());
        let backend = BlockSequenceBackend::detect();
        if self.is_empty() {
            self.build(backend, std::iter::once(value));
            return;
        }
        self.flush(backend);
        self.insert_inner(backend, index, value)
    }

    pub fn remove(&mut self, index: usize) -> Option<T> {
        if index >= self.len() {
            return None;
        }
        let backend = BlockSequenceBackend::detect();
        self.flush(backend);
        let i = self.bounds(index, index + 1).0;
        let at = self.position(i, index, 1);
        let n = self.block_len(i);
        let x = self.data[at];
        let tag = self.tags[i];
        let end = self.start(i) + n;
        self.data.copy_within(at + 1..end, at);
        self.sums[i] = K::sub(self.sums[i], K::map(K::sum(&[x]), tag, 1));
        for p in &mut self.offsets[i + 1..] {
            *p -= 1
        }
        if n <= B / 8 {
            self.fix(backend, i)
        }
        let mut one = [x];
        K::apply(&mut one, tag, backend);
        Some(K::decode(one[0]))
    }

    pub fn push(&mut self, value: T) {
        self.insert(self.len(), value)
    }

    pub fn pop(&mut self) -> Option<T> {
        self.remove(self.len().checked_sub(1)?)
    }

    pub fn fold<R>(&mut self, range: R) -> K::Output
    where
        R: RangeBounds<usize>,
    {
        let Range { start: l, end: r } = range
            .to_range_bounded(0, self.len())
            .expect("invalid range");
        if l >= r {
            return K::finish(K::sum(&[]));
        }
        let backend = BlockSequenceBackend::detect();
        self.flush(backend);
        #[cfg(target_arch = "x86_64")]
        if backend.avx2() {
            // SAFETY: AVX2 was detected above.
            return unsafe { self.fold_avx2(l, r) };
        }
        self.fold_inner(l, r)
    }

    pub fn reverse<R>(&mut self, range: R)
    where
        R: RangeBounds<usize>,
    {
        let Range { start: l, end: r } = range
            .to_range_bounded(0, self.len())
            .expect("invalid range");
        if r > l + 1 {
            let backend = BlockSequenceBackend::detect();
            self.flush(backend);
            self.reverse_range(backend, l, r);
        }
    }

    /// Buffers the action. Reading or editing the sequence applies the pending
    /// actions in order. At most `len() + 257` actions are buffered at a time.
    pub fn update<R>(&mut self, range: R, action: K::Action)
    where
        R: RangeBounds<usize>,
    {
        let Range { start: l, end: r } = range
            .to_range_bounded(0, self.len())
            .expect("invalid range");
        if l >= r {
            return;
        }
        if self.pending.len() > self.len() + 256 {
            self.flush(BlockSequenceBackend::detect())
        }
        self.pending.push((l as u32, r as u32, action))
    }

    pub fn partition_point_acc<F>(&mut self, left: usize, pred: F) -> usize
    where
        F: FnMut(&K::Output) -> bool,
    {
        self.find_boundary(left, false, pred)
    }

    pub fn rpartition_point_acc<F>(&mut self, right: usize, pred: F) -> usize
    where
        F: FnMut(&K::Output) -> bool,
    {
        self.find_boundary(right, true, pred)
    }

    pub fn rotate_left(&mut self, mid: usize) {
        self.swap_adjacent(0, mid, self.len())
    }

    pub fn rotate_right(&mut self, k: usize) {
        assert!(k <= self.len());
        self.rotate_left(self.len() - k)
    }

    /// Exchanges two adjacent slices, preserving their internal order.
    pub fn swap_adjacent(&mut self, left: usize, mid: usize, right: usize) {
        assert!(left <= mid && mid <= right && right <= self.len());
        if left != mid && mid != right {
            let backend = BlockSequenceBackend::detect();
            self.flush(backend);
            self.reverse_range(backend, left, mid);
            self.reverse_range(backend, mid, right);
            self.reverse_range(backend, left, right);
        }
    }

    /// Moves a slice to index `to` in the sequence left after removing it.
    pub fn move_range<R>(&mut self, range: R, to: usize)
    where
        R: RangeBounds<usize>,
    {
        let range = range
            .to_range_bounded(0, self.len())
            .expect("invalid range");
        assert!(range.start <= range.end && to <= self.len() - range.len());
        if to < range.start {
            self.swap_adjacent(to, range.start, range.end);
        } else {
            self.swap_adjacent(range.start, range.end, to + range.len());
        }
    }

    // The two boundary blocks can temporarily occupy one slot.
    const STRIDE: usize = 2 * B;

    fn build(&mut self, backend: BlockSequenceBackend, iter: impl IntoIterator<Item = T>) {
        let mut iter = iter.into_iter().map(K::encode).peekable();
        while let Some(&value) = iter.peek() {
            if self.is_empty() {
                self.offsets.push(0)
            }
            let start = self.data.len();
            self.data.extend(iter.by_ref().take(B));
            let n = self.data.len() - start;
            let len = self.len() + n;
            assert!(len < i32::MAX as usize);
            self.sums.push(K::sum(&self.data[start..]));
            self.slots.push(self.slots.len() as u32);
            self.offsets.push(len as u32);
            self.tags.push(K::tag_unit());
            if iter.peek().is_some() || start != 0 {
                self.data.resize(start + Self::STRIDE, value)
            }
        }
        if !self.is_empty() {
            self.fix(backend, self.slots.len() - 1);
        }
    }

    fn iter_inner(&mut self, backend: BlockSequenceBackend) -> impl DoubleEndedIterator<Item = T> {
        for i in 0..self.slots.len() {
            self.expose(backend, i)
        }
        self.reversals_left = 0;
        let seq = &*self;
        (0..seq.slots.len()).flat_map(move |i| {
            let n = seq.block_len(i);
            let v = &seq.data[seq.start(i)..][..n];
            (0..n).map(move |j| {
                let k = if seq.slots[i] >> 31 != 0 {
                    n - 1 - j
                } else {
                    j
                };
                K::decode(v[k])
            })
        })
    }

    fn insert_inner(&mut self, backend: BlockSequenceBackend, index: usize, value: T) {
        assert!(self.len() < i32::MAX as usize - 1);
        let i = self.bounds(0, index).1;
        self.expose(backend, i);
        let n = self.block_len(i);
        let at = self.position(i, index, 0);
        let x = K::encode(value);
        let end = self.start(i) + n;
        if self.data.len() == end {
            if n == B {
                self.data.resize(Self::STRIDE, x)
            } else {
                self.data.push(x)
            }
        }
        self.data.copy_within(at..end, at + 1);
        self.data[at] = x;
        self.sums[i] = K::combine(self.sums[i], K::sum(&[x]));
        for p in &mut self.offsets[i + 1..] {
            *p += 1
        }
        if n == B {
            self.fix(backend, i)
        }
    }

    fn reverse_range(&mut self, backend: BlockSequenceBackend, l: usize, r: usize) {
        #[cfg(target_arch = "x86_64")]
        let (i, j) = if backend.avx2() {
            // SAFETY: AVX2 was detected above.
            unsafe { self.reverse_avx2(backend, l, r) }
        } else {
            self.reverse_inner(backend, l, r)
        };
        #[cfg(not(target_arch = "x86_64"))]
        let (i, j) = self.reverse_inner(backend, l, r);
        if i != j {
            self.fix(backend, j);
            self.fix(backend, i)
        }
    }

    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2")]
    fn fold_avx2(&self, l: usize, r: usize) -> K::Output {
        self.fold_inner(l, r)
    }

    #[inline(always)]
    fn fold_inner(&self, l: usize, r: usize) -> K::Output {
        let (i, j) = self.bounds(l, r);
        if i == j {
            return K::finish(self.part(i, l, r));
        }
        let a = self.part(i, l, self.offsets[i + 1] as usize);
        let b = self.part(j, self.offsets[j] as usize, r);
        K::finish(K::combine(
            K::combine(a, b),
            K::sum_blocks(&self.sums[i + 1..j]),
        ))
    }

    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2")]
    fn reverse_avx2(
        &mut self,
        backend: BlockSequenceBackend,
        l: usize,
        r: usize,
    ) -> (usize, usize) {
        self.reverse_inner(backend, l, r)
    }

    #[inline(always)]
    fn reverse_inner(
        &mut self,
        backend: BlockSequenceBackend,
        l: usize,
        r: usize,
    ) -> (usize, usize) {
        let (i, j) = self.bounds(l, r);
        if i == j {
            let at = self.position(i, l, r - l);
            self.data[at..at + r - l].reverse();
            return (i, j);
        }
        let (mut x, mut y) = (
            l - self.offsets[i] as usize,
            self.offsets[j + 1] as usize - r,
        );
        let (a, b) = (self.start(i), self.start(j));
        let (n, m) = (self.block_len(i), self.block_len(j));
        let total = K::combine(self.sums[i], self.sums[j]);
        if self.reversals_left != 0 {
            self.reversals_left -= 1;
            if self.reversals_left == 0 {
                for k in 0..self.slots.len() {
                    self.expose(backend, k)
                }
            }
        }
        reverse_by(&mut self.slots[i + 1..j], |v| !v);
        reverse_by(&mut self.sums[i + 1..j], |v| v);
        if self.reversals_left != 0 {
            reverse_by(&mut self.tags[i + 1..j], |v| v)
        }
        self.expose(backend, i);
        self.expose(backend, j);
        reverse_by(&mut self.offsets[i + 1..=j], |v| (l + r) as u32 - v);
        // Exchange physical suffixes. If both point outwards exchange the
        // complementary pieces and the two block handles instead.
        if self.slots[i] >> 31 != 0 && self.slots[j] >> 31 == 0 {
            x = n - x;
            y = m - y;
            (self.slots[i], self.slots[j]) = (!self.slots[j], !self.slots[i]);
        } else {
            if self.slots[i] >> 31 != 0 {
                reverse_by(&mut self.data[a..a + n], |v| v);
                self.slots[i] = !self.slots[i]
            }
            if self.slots[j] >> 31 == 0 {
                reverse_by(&mut self.data[b..b + m], |v| v);
                self.slots[j] = !self.slots[j]
            }
        }
        let count = (n - x).max(m - y);
        let [u, v] = self
            .data
            .get_disjoint_mut([a + x..a + x + count, b + y..b + y + count])
            .unwrap();
        u.swap_with_slice(v);
        let (s, t) = (self.block_len(i), self.block_len(j));
        let (p, q) = if s < t { (i, j) } else { (j, i) };
        let start = self.start(p);
        self.sums[p] = K::sum(&self.data[start..start + s.min(t)]);
        self.sums[q] = K::sub(total, self.sums[p]);
        (i, j)
    }

    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2")]
    fn update_avx2(&mut self, backend: BlockSequenceBackend, l: usize, r: usize, tag: K::Tag) {
        self.update_inner(backend, l, r, tag)
    }

    #[inline(always)]
    fn update_inner(&mut self, backend: BlockSequenceBackend, l: usize, r: usize, tag: K::Tag) {
        let (i, j) = self.bounds(l, r);
        if i == j {
            self.edit(backend, i, l, r, tag);
            return;
        }
        self.edit(backend, i, l, self.offsets[i + 1] as usize, tag);
        self.edit(backend, j, self.offsets[j] as usize, r, tag);
        K::update_blocks(
            &mut self.sums[i + 1..j],
            &mut self.tags[i + 1..j],
            &self.offsets[i + 1..=j],
            tag,
            backend,
        )
    }

    fn find_boundary<F>(&mut self, at: usize, back: bool, mut pred: F) -> usize
    where
        F: FnMut(&K::Output) -> bool,
    {
        self.flush(BlockSequenceBackend::detect());
        let mut pos = at.min(self.len());
        let end = if back { 0 } else { self.len() };
        if pos == end {
            return pos;
        }
        let (left, right) = self.bounds(pos, pos);
        let mut i = if back { right } else { left };
        let mut sum = K::sum(&[]);
        loop {
            let l = self.offsets[i] as usize;
            let r = self.offsets[i + 1] as usize;
            let mut stop = if back { l } else { r };
            let part = if pos == if back { r } else { l } {
                self.sums[i]
            } else {
                self.part(i, pos.min(stop), pos.max(stop))
            };
            let next = K::combine(sum, part);
            if !pred(&K::finish(next)) {
                while pos.abs_diff(stop) > 1 {
                    let mid = (pos + stop) / 2;
                    let next = K::combine(sum, self.part(i, pos.min(mid), pos.max(mid)));
                    if pred(&K::finish(next)) {
                        sum = next;
                        pos = mid;
                    } else {
                        stop = mid;
                    }
                }
                return pos;
            }
            if stop == end {
                return end;
            }
            sum = next;
            pos = stop;
            i = if back { i - 1 } else { i + 1 };
        }
    }

    #[inline(always)]
    fn edit(&mut self, backend: BlockSequenceBackend, i: usize, l: usize, r: usize, tag: K::Tag) {
        let off = self.start(i);
        let n = self.block_len(i);
        let x = self.position(i, l, r - l) - off;
        let y = x + (r - l);
        let old = self.tags[i];
        let v = &mut self.data[off..off + n];
        K::apply(&mut v[x..y], K::compose(old, tag), backend);
        if old != K::tag_unit() {
            K::apply(&mut v[..x], old, backend);
            K::apply(&mut v[y..], old, backend)
        }
        self.tags[i] = K::tag_unit();
        self.sums[i] = K::sum(v);
    }

    #[inline]
    fn block_len(&self, i: usize) -> usize {
        (self.offsets[i + 1] - self.offsets[i]) as usize
    }

    #[inline]
    fn start(&self, i: usize) -> usize {
        let s = self.slots[i];
        (s ^ ((s as i32 >> 31) as u32)) as usize * Self::STRIDE
    }

    #[inline]
    fn position(&self, i: usize, p: usize, len: usize) -> usize {
        self.start(i)
            + if self.slots[i] >> 31 == 0 {
                p - self.offsets[i] as usize
            } else {
                self.offsets[i + 1] as usize - p - len
            }
    }

    #[inline(always)]
    fn part(&self, i: usize, l: usize, r: usize) -> K::Summary {
        let at = self.position(i, l, r - l);
        K::map(K::sum(&self.data[at..at + r - l]), self.tags[i], r - l)
    }

    #[inline]
    fn bounds(&self, l: usize, r: usize) -> (usize, usize) {
        let (mut i, mut j) = (0, 0);
        let mut n = self.slots.len();
        while n > 1 {
            let h = n / 2;
            i = std::hint::select_unpredictable(self.offsets[i + h] <= l as u32, i + h, i);
            j = std::hint::select_unpredictable(self.offsets[j + h] < r as u32, j + h, j);
            n -= h
        }
        (i, j)
    }

    fn flush(&mut self, backend: BlockSequenceBackend) {
        if !self.pending.is_empty() {
            self.apply_pending(backend);
        }
    }

    fn apply_pending(&mut self, backend: BlockSequenceBackend) {
        let mut updates = std::mem::take(&mut self.pending);
        let values = if updates.len() > self.len() / 16 + 128 {
            let n = self.len();
            let mut iter = self.iter_inner(backend);
            K::update_values((0..n).map(|_| iter.next().unwrap()), &updates)
        } else {
            None
        };
        if let Some(values) = values {
            self.clear();
            self.build(backend, values)
        } else {
            self.reversals_left = self.slots.len();
            for &(l, r, action) in &updates {
                let (l, r, tag) = (l as usize, r as usize, K::prepare(action));
                #[cfg(target_arch = "x86_64")]
                if backend.avx2() {
                    // SAFETY: AVX2 was detected above.
                    unsafe { self.update_avx2(backend, l, r, tag) };
                    continue;
                }
                self.update_inner(backend, l, r, tag)
            }
        }
        updates.clear();
        self.pending = updates
    }

    #[inline]
    fn expose(&mut self, backend: BlockSequenceBackend, i: usize) {
        let tag = self.tags[i];
        if tag != K::tag_unit() {
            let at = self.start(i);
            let n = self.block_len(i);
            K::apply(&mut self.data[at..at + n], tag, backend);
            self.tags[i] = K::tag_unit()
        }
    }

    #[inline]
    fn normalize(&mut self, backend: BlockSequenceBackend, i: usize) {
        self.expose(backend, i);
        if self.slots[i] >> 31 != 0 {
            let at = self.start(i);
            let n = self.block_len(i);
            self.data[at..at + n].reverse();
            self.slots[i] = !self.slots[i]
        }
    }

    #[inline]
    fn fix(&mut self, backend: BlockSequenceBackend, mut i: usize) {
        let mut n = self.block_len(i);
        if n < B / 8 {
            if self.slots.len() == 1 {
                if n == 0 {
                    self.clear()
                }
                return;
            }
            if i + 1 == self.slots.len() {
                i -= 1
            }
            self.normalize(backend, i);
            self.normalize(backend, i + 1);
            let a = self.start(i);
            let b = self.start(i + 1);
            n = self.block_len(i) + self.block_len(i + 1);
            let (l, r) = (self.block_len(i), self.block_len(i + 1));
            self.data.copy_within(b..b + r, a + l);
            self.free.push(self.slots.remove(i + 1) as usize);
            let s = self.sums.remove(i + 1);
            self.sums[i] = K::combine(self.sums[i], s);
            self.tags.remove(i + 1);
            self.offsets.remove(i + 1);
        }
        if n > B {
            self.normalize(backend, i);
            let a = self.start(i);
            let id = self.free.pop().unwrap_or_else(|| {
                let id = self.data.len() / Self::STRIDE;
                self.data
                    .resize(self.data.len() + Self::STRIDE, self.data[a]);
                id
            });
            self.data.copy_within(a + n / 2..a + n, id * Self::STRIDE);
            self.offsets.insert(i + 1, self.offsets[i] + (n / 2) as u32);
            self.slots.insert(i + 1, id as u32);
            let s = K::sum(&self.data[a..a + n / 2]);
            self.sums.insert(i + 1, K::sub(self.sums[i], s));
            self.sums[i] = s;
            self.tags.insert(i + 1, K::tag_unit());
        }
    }
}

// The outer chunks may overlap the inner ones. Their original values are
// saved first, and both writes agree for every overlapping destination.
#[inline(always)]
fn reverse_by<T>(v: &mut [T], f: impl Fn(T) -> T)
where
    T: Copy,
{
    let n = v.len();
    if n < 8 {
        v.reverse();
        for x in v {
            *x = f(*x)
        }
        return;
    }
    let read = |v: &[T], i| {
        let mut a = *v[i..].first_chunk::<8>().unwrap();
        a.reverse();
        a.map(&f)
    };
    let write = |v: &mut [T], i, x| *v[i..].first_chunk_mut().unwrap() = x;
    let a = read(v, 0);
    let b = read(v, n - 8);
    let middle = n.div_ceil(2);
    let mut k = (middle - 1) % 8 + 1;
    while k < middle {
        let c = read(v, k);
        let d = read(v, n - k - 8);
        write(v, k, d);
        write(v, n - k - 8, c);
        k += 8;
    }
    write(v, 0, b);
    write(v, n - 8, a)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::{WithEmptySegment, Xorshift, testutil::sequence_cases};

    struct Xor;

    impl BlockSequenceKernel<u64> for Xor {
        type Value = u64;
        type Summary = u64;
        type Output = u64;
        type Tag = [u64; 2];
        type Action = [u64; 2];
        fn encode(x: u64) -> u64 {
            x
        }
        fn decode(x: u64) -> u64 {
            x
        }
        fn finish(x: u64) -> u64 {
            x
        }
        fn sum(v: &[u64]) -> u64 {
            v.iter().fold(0, |a, b| a ^ b)
        }
        fn sum_blocks(v: &[u64]) -> u64 {
            Self::sum(v)
        }
        fn combine(left: u64, right: u64) -> u64 {
            left ^ right
        }
        fn sub(a: u64, b: u64) -> u64 {
            a ^ b
        }
        fn tag_unit() -> [u64; 2] {
            [u64::MAX, 0]
        }
        fn map(x: u64, [mask, flip]: [u64; 2], n: usize) -> u64 {
            (x & mask) ^ if n % 2 == 1 { flip } else { 0 }
        }
        fn apply(v: &mut [u64], [mask, flip]: [u64; 2], _: BlockSequenceBackend) {
            for x in v {
                *x = (*x & mask) ^ flip;
            }
        }
        fn prepare(action: Self::Action) -> [u64; 2] {
            action
        }
        fn compose([a, b]: [u64; 2], [c, d]: [u64; 2]) -> [u64; 2] {
            [a & c, (b & c) ^ d]
        }
    }

    #[test]
    fn edits() {
        let mut rng = Xorshift::default();
        let cases = sequence_cases(&mut rng, 0u64..=u64::MAX, 0..=1025);
        let mut ops = Xorshift::default();
        for mut values in cases {
            let mut seq =
                BlockSequence::<_, AdditiveOperation<i128>, 17>::with_capacity(values.len());
            let capacity = seq.data.capacity();
            assert!(capacity >= values.len());
            seq.extend(values.iter().copied());
            assert_eq!(seq.data.capacity(), capacity);
            let mut peak = 0;
            for step in 0..1536 {
                let n = values.len();
                let (l, r) = ops.random(WithEmptySegment(n));
                let x = ops.random(0..=u64::MAX);
                let kind = if step < 10 { step } else { ops.random(0..11) };
                match kind {
                    0 => {
                        seq.insert(l, x);
                        values.insert(l, x);
                    }
                    1 => {
                        assert_eq!(seq.remove(r), (r < n).then(|| values.remove(r)));
                    }
                    2 if l < n => {
                        seq.modify(l, |old| old ^ x);
                        values[l] ^= x;
                    }
                    3 => {
                        seq.push(x);
                        values.push(x);
                    }
                    4 => assert_eq!(seq.pop(), values.pop()),
                    5 => {
                        seq.rotate_left(l);
                        values.rotate_left(l);
                    }
                    6 => {
                        seq.rotate_right(r);
                        values.rotate_right(r);
                    }
                    7 => {
                        let m = ops.random(l..=r);
                        seq.swap_adjacent(l, m, r);
                        values[l..r].rotate_left(m - l);
                    }
                    8 => {
                        let to = ops.random(0..=n - (r - l));
                        seq.move_range(l..r, to);
                        let part: Vec<_> = values.drain(l..r).collect();
                        values.splice(to..to, part);
                    }
                    _ => {
                        seq.reverse(l..r);
                        values[l..r].reverse();
                    }
                }
                assert_eq!(seq.len(), values.len());
                assert_eq!(seq.get(l), values.get(l).copied());
                peak = peak.max(seq.slots.len());
                if step % 32 == 0 {
                    let min = if seq.slots.len() > 1 { 17 / 8 } else { 1 };
                    assert!(
                        seq.offsets
                            .windows(2)
                            .all(|w| (min..=17).contains(&(w[1] - w[0])))
                    );
                    // A swap can split a block in each of its first two reversals.
                    assert!(seq.data.len() <= 34 * (peak + 2));
                    assert!(seq.iter().rev().eq(values.iter().rev().copied()));
                    assert_eq!(seq.fold(..), values.iter().map(|&x| i128::from(x)).sum());
                }
            }
            seq.update(.., ());
            assert!(seq.iter().eq(values));
            seq.update(.., ());
            seq.clear();
            assert!(seq.is_empty());
            assert_eq!((seq.get(0), seq.pop(), seq.remove(0)), (None, None, None));
            seq.rotate_right(0);
            seq.move_range(.., 0);
            seq.extend([1, 2]);
            seq.extend([3, 4]);
            assert!(seq.iter().eq(1..=4));
        }
    }

    #[test]
    fn boundaries() {
        let mut rng = Xorshift::default();
        for n in 0..=480 {
            let mut values: Vec<i128> = (0..n).map(|_| rng.random(0..=8)).collect();
            let mut seq: BlockSequence<_, AdditiveOperation<i128>, 8> =
                values.iter().copied().collect();
            for k in 0..=n {
                let (l, r) = rng.random(WithEmptySegment(n));
                seq.reverse(l..r);
                values[l..r].reverse();
                let limit = values[l..r].iter().sum();
                assert_eq!(seq.fold(l..r), limit);
                let mut sum = 0;
                let right = values[k..]
                    .iter()
                    .take_while(|&&x| {
                        sum += x;
                        sum <= limit
                    })
                    .count();
                sum = 0;
                let left = values[..k]
                    .iter()
                    .rev()
                    .take_while(|&&x| {
                        sum += x;
                        sum <= limit
                    })
                    .count();
                assert_eq!(seq.partition_point_acc(k, |&x| x <= limit), k + right);
                assert_eq!(seq.rpartition_point_acc(k, |&x| x <= limit), k - left);
            }
            assert_eq!(seq.partition_point_acc(n + 1, |_| true), n);
            assert_eq!(seq.rpartition_point_acc(n + 1, |_| true), 0);
        }
    }

    #[test]
    fn bitwise_actions() {
        let mut rng = Xorshift::default();
        for n in 0..=256 {
            let mut values: Vec<u64> = (0..n).map(|_| rng.random(0..=u64::MAX)).collect();
            let mut seq: BlockSequence<_, Xor, 13> = BlockSequence::default();
            seq.extend(values.iter().copied());
            for step in 0..1024 {
                let (l, r) = rng.random(WithEmptySegment(n));
                let mask = rng.random(0..=u64::MAX);
                let flip = rng.random(0..=u64::MAX);
                seq.update(l..r, [mask, flip]);
                for x in &mut values[l..r] {
                    *x = (*x & mask) ^ flip;
                }
                if step < 640 {
                    assert!(seq.pending.len() <= n + 257);
                    continue;
                }
                let (l, r) = rng.random(WithEmptySegment(n));
                seq.reverse(l..r);
                values[l..r].reverse();
                assert_eq!(seq.fold(l..r), values[l..r].iter().fold(0, |a, b| a ^ b));
            }
            // No further updates while the last block tags are being retired.
            seq.update(..n / 2, [0, 1]);
            values[..n / 2].fill(1);
            for _ in 0..2 * seq.slots.len() {
                let (l, r) = rng.random(WithEmptySegment(n));
                seq.reverse(l..r);
                values[l..r].reverse();
            }
            assert!(seq.iter().eq(values.iter().copied()));
        }
    }
}
