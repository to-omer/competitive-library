use super::{
    Allocator, BoxAllocator, LazyMapAct, LazyMapMonoid, LazyMapMonoidWithKeyAct, MapAgg,
    MemoryPool, RangeBoundsExt, ReversibleMapMonoid,
    binary_search_tree::{
        BstDataAccess, BstDataMutRef, BstImmutRef, BstNode, BstRoot, BstSeeker, BstSpec, EqualSide,
        data::{self, LazyMapElement, ReversibleSize},
        node::WithNoParent,
        seeker::{SeekByAccCond, SeekByRaccCond, SeekBySize},
        split::Split3,
    },
    splay_operations,
};
use std::{
    cmp::Ordering,
    fmt::{self, Debug},
    marker::PhantomData,
    mem::ManuallyDrop,
    ops::{DerefMut, RangeBounds},
};

type ImplicitSplayTreeRoot<T> = BstRoot<ImplicitSplayTreeSpec<T>>;
type ImplicitSplayTreeNode<T> = BstNode<ImplicitSplayTreeData<T>>;

pub struct ImplicitSplayTreeSpec<T> {
    _marker: PhantomData<fn() -> T>,
}

pub struct ImplicitSplayTreeData<T>
where
    T: LazyMapMonoid,
{
    value: LazyMapElement<T>,
    size: ReversibleSize,
}

impl<T> Debug for ImplicitSplayTreeData<T>
where
    T: LazyMapMonoid<Key: Debug>,
    MapAgg<T>: Debug,
    LazyMapAct<T>: Debug,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ImplicitSplayTreeData")
            .field("value", &self.value)
            .field("size", &self.size.total())
            .field("rev", &self.size.is_reversed())
            .finish()
    }
}

impl<T> data::BstSize for ImplicitSplayTreeData<T>
where
    T: LazyMapMonoid,
{
    fn bst_size(&self) -> usize {
        self.size.total()
    }
}

impl<T> BstDataAccess<data::marker::LazyMap> for ImplicitSplayTreeData<T>
where
    T: LazyMapMonoid,
{
    type Value = LazyMapElement<T>;

    fn bst_data(&self) -> &Self::Value {
        &self.value
    }

    fn bst_data_mut(&mut self) -> &mut Self::Value {
        &mut self.value
    }
}

impl<T> ImplicitSplayTreeSpec<T>
where
    T: LazyMapMonoidWithKeyAct + ReversibleMapMonoid,
{
    fn reverse(mut node: BstDataMutRef<'_, Self>) {
        node.swap_children();
        let data = node.data_mut();
        T::toggle(&mut data.value.agg);
        data.size.reverse();
    }
}

impl<T> BstSpec for ImplicitSplayTreeSpec<T>
where
    T: LazyMapMonoidWithKeyAct + ReversibleMapMonoid,
{
    type Parent = WithNoParent<Self::Data>;
    type Data = ImplicitSplayTreeData<T>;

    fn top_down(mut node: BstDataMutRef<'_, Self>) {
        LazyMapElement::top_down(node.reborrow_datamut());
        if node.reborrow().into_data().size.is_reversed() {
            node.data_mut().size.clear_reverse();
            if let Ok(left) = node.reborrow_datamut().left().descend() {
                Self::reverse(left);
            }
            if let Ok(right) = node.reborrow_datamut().right().descend() {
                Self::reverse(right);
            }
        }
    }

    fn bottom_up(mut node: BstDataMutRef<'_, Self>) {
        LazyMapElement::bottom_up(node.reborrow_datamut());
        node.data_mut().size = ReversibleSize::from_children(node.reborrow());
    }

    fn left_size(node: BstImmutRef<'_, Self>) -> usize {
        node.reborrow().into_data().size.left_size()
    }

    fn merge(
        left: Option<ImplicitSplayTreeRoot<T>>,
        right: Option<ImplicitSplayTreeRoot<T>>,
    ) -> Option<ImplicitSplayTreeRoot<T>> {
        splay_operations::merge(left, right)
    }

    fn split<Seeker>(
        node: Option<ImplicitSplayTreeRoot<T>>,
        seeker: Seeker,
        equal_side: EqualSide,
    ) -> (
        Option<ImplicitSplayTreeRoot<T>>,
        Option<ImplicitSplayTreeRoot<T>>,
    )
    where
        Seeker: BstSeeker<Spec = Self>,
    {
        splay_operations::split(node, seeker, equal_side)
    }
}

/// A self-adjusting sequence for repeated edits near the same positions.
/// Operations take amortized O(log n) when aggregate actions always succeed.
/// Failed actions can visit the entire subtree. Prefer `ImplicitTreap` for
/// random range queries with fallible actions and `ImplicitAvlTree` for total actions.
/// Use `BoxAllocator<_>` to split and append independent trees. The default
/// pool keeps all nodes in one tree and supports `with_capacity`.
pub struct ImplicitSplayTree<T, A = MemoryPool<ImplicitSplayTreeNode<T>>>
where
    T: LazyMapMonoidWithKeyAct + ReversibleMapMonoid,
    A: Allocator<ImplicitSplayTreeNode<T>>,
{
    root: Option<ImplicitSplayTreeRoot<T>>,
    length: usize,
    allocator: ManuallyDrop<A>,
    _marker: PhantomData<fn() -> T>,
}

impl<T, A> Default for ImplicitSplayTree<T, A>
where
    T: LazyMapMonoidWithKeyAct + ReversibleMapMonoid,
    A: Allocator<ImplicitSplayTreeNode<T>> + Default,
{
    fn default() -> Self {
        Self {
            root: None,
            length: 0,
            allocator: ManuallyDrop::new(A::default()),
            _marker: PhantomData,
        }
    }
}

impl<T, A> Drop for ImplicitSplayTree<T, A>
where
    T: LazyMapMonoidWithKeyAct + ReversibleMapMonoid,
    A: Allocator<ImplicitSplayTreeNode<T>>,
{
    fn drop(&mut self) {
        self.clear();
        // SAFETY: the tree no longer owns nodes and the allocator is dropped once.
        unsafe {
            ManuallyDrop::drop(&mut self.allocator);
        }
    }
}

impl<T> ImplicitSplayTree<T>
where
    T: LazyMapMonoidWithKeyAct + ReversibleMapMonoid,
{
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            root: None,
            length: 0,
            allocator: ManuallyDrop::new(MemoryPool::with_capacity(capacity)),
            _marker: PhantomData,
        }
    }
}

impl<T, A> ImplicitSplayTree<T, A>
where
    T: LazyMapMonoidWithKeyAct + ReversibleMapMonoid,
    A: Allocator<ImplicitSplayTreeNode<T>>,
{
    fn node(&mut self, key: T::Key) -> ImplicitSplayTreeRoot<T> {
        unsafe {
            BstRoot::from_data(
                ImplicitSplayTreeData {
                    value: LazyMapElement::from_key(key),
                    size: ReversibleSize::new(0, 0),
                },
                self.allocator.deref_mut(),
            )
        }
    }

    #[inline]
    fn splay<Seeker>(&mut self, seeker: Seeker) -> Option<Ordering>
    where
        Seeker: BstSeeker<Spec = ImplicitSplayTreeSpec<T>>,
    {
        let (ordering, root) = splay_operations::splay(self.root.take()?, seeker);
        self.root = Some(root);
        Some(ordering)
    }

    pub fn len(&self) -> usize {
        self.length
    }

    pub fn is_empty(&self) -> bool {
        self.length == 0
    }

    pub fn clear(&mut self) {
        self.length = 0;
        if let Some(root) = self.root.take() {
            // SAFETY: this tree owns all nodes allocated by its allocator.
            unsafe { root.into_dying().drop_all(self.allocator.deref_mut()) }
        }
    }

    pub fn update<R>(&mut self, range: R, act: LazyMapAct<T>)
    where
        R: RangeBounds<usize>,
    {
        let mut split = Split3::seek_by_size(&mut self.root, range);
        if let Some(root) = split.mid_datamut() {
            LazyMapElement::update_act(root, &act);
        }
    }

    pub fn fold<R>(&mut self, range: R) -> MapAgg<T>
    where
        R: RangeBounds<usize>,
    {
        let split = Split3::seek_by_size(&mut self.root, range);
        split
            .mid()
            .map(|node| node.into_data().value.agg.clone())
            .unwrap_or_else(T::agg_unit)
    }

    pub fn reverse<R>(&mut self, range: R)
    where
        R: RangeBounds<usize>,
    {
        let mut split = Split3::seek_by_size(&mut self.root, range);
        if let Some(root) = split.mid_datamut() {
            ImplicitSplayTreeSpec::reverse(root);
        }
    }

    pub fn get(&mut self, index: usize) -> Option<&T::Key> {
        if index >= self.length {
            return None;
        }
        self.splay(SeekBySize::new(index));
        Some(&self.root.as_ref()?.reborrow().into_data().value.key)
    }

    pub fn modify<F>(&mut self, index: usize, f: F)
    where
        F: FnOnce(&T::Key) -> T::Key,
    {
        assert!(index < self.length);
        self.splay(SeekBySize::new(index));
        let mut root = self.root.as_mut().unwrap().borrow_datamut();
        ImplicitSplayTreeSpec::top_down(root.reborrow_datamut());
        {
            let data = root.data_mut();
            data.value.key = f(&data.value.key);
        }
        ImplicitSplayTreeSpec::bottom_up(root);
    }

    pub fn insert(&mut self, index: usize, key: T::Key) {
        assert!(index <= self.length);
        let mut node = self.node(key);
        let (left, right) = if index == 0 {
            (None, self.root.take())
        } else if index == self.length {
            (self.root.take(), None)
        } else {
            ImplicitSplayTreeSpec::split(
                self.root.take(),
                SeekBySize::new(index - 1),
                EqualSide::Left,
            )
        };
        if let Some(left) = left {
            unsafe { node.borrow_mut().left_mut().set(left) };
        }
        if let Some(right) = right {
            unsafe { node.borrow_mut().right_mut().set(right) };
        }
        ImplicitSplayTreeSpec::bottom_up(node.borrow_datamut());
        self.root = Some(node);
        self.length += 1;
    }

    pub fn remove(&mut self, index: usize) -> Option<T::Key> {
        if index >= self.length {
            return None;
        }
        self.splay(SeekBySize::new(index));
        let mut node = self.root.take().unwrap();
        ImplicitSplayTreeSpec::top_down(node.borrow_datamut());
        let left = unsafe { node.borrow_mut().left_mut().take() };
        let right = unsafe { node.borrow_mut().right_mut().take() };
        self.root = ImplicitSplayTreeSpec::merge(left, right);
        self.length -= 1;
        let data = unsafe { node.into_dying().into_data(self.allocator.deref_mut()) };
        Some(data.value.key)
    }

    pub fn push(&mut self, key: T::Key) {
        self.insert(self.len(), key)
    }

    pub fn pop(&mut self) -> Option<T::Key> {
        self.remove(self.len().checked_sub(1)?)
    }

    /// Propagates pending actions and collects references in O(n) time and space.
    pub fn iter(&mut self) -> impl DoubleEndedIterator<Item = &T::Key> {
        super::implicit_tree::iter(&mut self.root, self.length).map(|data| &data.value.key)
    }

    pub fn partition_point_acc<F>(&mut self, left: usize, mut pred: F) -> usize
    where
        F: FnMut(&MapAgg<T>) -> bool,
    {
        let mut split3 = Split3::seek_by_size(&mut self.root, left..);
        let front_size = split3
            .left()
            .map(|node| node.into_data().size.total())
            .unwrap_or_default();
        let split = split3.split_mid(SeekByAccCond::new(|acc| !pred(acc)), EqualSide::Right);
        let index = split
            .left()
            .map(|node| node.into_data().size.total())
            .unwrap_or_default();
        front_size + index
    }

    pub fn rpartition_point_acc<F>(&mut self, right: usize, mut pred: F) -> usize
    where
        F: FnMut(&MapAgg<T>) -> bool,
    {
        let mut split3 = Split3::seek_by_size(&mut self.root, ..right);
        let split = split3.split_mid(SeekByRaccCond::new(|acc| !pred(acc)), EqualSide::Left);
        split
            .left()
            .map(|node| node.into_data().size.total())
            .unwrap_or_default()
    }

    pub fn rotate_left(&mut self, mid: usize) {
        assert!(mid <= self.length);
        if mid == 0 || mid == self.length {
            return;
        }
        let (left, right) =
            ImplicitSplayTreeSpec::split(self.root.take(), SeekBySize::new(mid), EqualSide::Right);
        self.root = ImplicitSplayTreeSpec::merge(right, left);
    }

    pub fn rotate_right(&mut self, k: usize) {
        assert!(k <= self.length);
        self.rotate_left(self.length - k);
    }

    /// Exchanges two adjacent slices, preserving their internal order.
    pub fn swap_adjacent(&mut self, left: usize, mid: usize, right: usize) {
        assert!(left <= mid && mid <= right && right <= self.length);
        let mut parts = Split3::seek_by_size(&mut self.root, left..right);
        parts
            .split_mid(SeekBySize::new(mid - left), EqualSide::Right)
            .manually_merge(|a, b| ImplicitSplayTreeSpec::merge(b, a));
    }

    /// Moves a slice to index `to` in the sequence left after removing it.
    pub fn move_range<R>(&mut self, range: R, to: usize)
    where
        R: RangeBounds<usize>,
    {
        let range = range
            .to_range_bounded(0, self.length)
            .expect("invalid range");
        assert!(range.start <= range.end && to <= self.length - range.len());
        if to < range.start {
            self.swap_adjacent(to, range.start, range.end);
        } else {
            self.swap_adjacent(range.start, range.end, to + range.len());
        }
    }
}

impl<T> ImplicitSplayTree<T, BoxAllocator<ImplicitSplayTreeNode<T>>>
where
    T: LazyMapMonoidWithKeyAct + ReversibleMapMonoid,
{
    /// Returns the suffix starting at `at`, leaving the prefix in this tree.
    pub fn split_off(&mut self, at: usize) -> Self {
        assert!(at <= self.length);
        let (left, right) =
            ImplicitSplayTreeSpec::split(self.root.take(), SeekBySize::new(at), EqualSide::Right);
        self.root = left;
        let length = self.length - at;
        self.length = at;
        Self {
            root: right,
            length,
            allocator: ManuallyDrop::default(),
            _marker: PhantomData,
        }
    }

    /// Moves all elements of `other` to the end of this tree, leaving `other` empty.
    pub fn append(&mut self, other: &mut Self) {
        self.root = ImplicitSplayTreeSpec::merge(self.root.take(), other.root.take());
        self.length += std::mem::take(&mut other.length);
    }
}

impl<T, A> Extend<T::Key> for ImplicitSplayTree<T, A>
where
    T: LazyMapMonoidWithKeyAct + ReversibleMapMonoid,
    A: Allocator<ImplicitSplayTreeNode<T>>,
{
    fn extend<I>(&mut self, iter: I)
    where
        I: IntoIterator<Item = T::Key>,
    {
        let nodes = iter
            .into_iter()
            .map(|key| self.node(key))
            .collect::<Vec<_>>();
        let len = nodes.len();
        let root = if len == 0 {
            None
        } else {
            let mut stack = Vec::with_capacity(64);
            stack.push((0, len, None::<(usize, usize)>, false));
            while let Some((start, end, parent, visited)) = stack.pop() {
                if start == end {
                    continue;
                }
                let mid = start + (end - start) / 2;
                if visited {
                    ImplicitSplayTreeSpec::bottom_up(
                        unsafe { BstRoot::new_unchecked(nodes[mid].node) }.borrow_datamut(),
                    );
                    continue;
                }
                if let Some((parent, direction)) = parent {
                    let mut parent = nodes[parent].node;
                    unsafe { parent.as_mut().child[direction] = Some(nodes[mid].node) };
                }
                stack.push((start, end, parent, true));
                stack.push((mid + 1, end, Some((mid, 1)), false));
                stack.push((start, mid, Some((mid, 0)), false));
            }
            Some(unsafe { BstRoot::new_unchecked(nodes[len / 2].node) })
        };
        self.root = ImplicitSplayTreeSpec::merge(self.root.take(), root);
        self.length += len;
    }
}

impl<T, A> FromIterator<T::Key> for ImplicitSplayTree<T, A>
where
    T: LazyMapMonoidWithKeyAct + ReversibleMapMonoid,
    A: Allocator<ImplicitSplayTreeNode<T>> + Default,
{
    fn from_iter<I>(iter: I) -> Self
    where
        I: IntoIterator<Item = T::Key>,
    {
        let mut seq = Self::default();
        seq.extend(iter);
        seq
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::{
        WithEmptySegment, Xorshift,
        testutil::{ConcatUpdate, sequence_cases},
    };

    #[test]
    fn test_implicit_splay_tree() {
        const MAX_LEN: usize = 1024;
        const MAX_VALUE: i64 = 1_000_000_000;
        let mut input_rng = Xorshift::default();
        let mut rng = Xorshift::default();
        for (case, mut arr) in
            sequence_cases(&mut input_rng, -MAX_VALUE..=MAX_VALUE, 0..=MAX_LEN).enumerate()
        {
            let initial_len = arr.len();
            let mut tree = ImplicitSplayTree::<ConcatUpdate>::new();
            tree.extend(arr.iter().copied());
            assert_eq!(tree.fold(..), arr, "case {case}");
            assert_eq!(tree.remove(arr.len()), None);
            for step in 0..initial_len / 2 + 10 {
                let n = arr.len();
                let kind = if step < 10 { step } else { rng.random(0..10) };
                let index = rng.random(0..=n);
                let (l, r) = rng.random(WithEmptySegment(n));
                let value = rng.random(-MAX_VALUE..=MAX_VALUE);
                match kind {
                    0 if n < MAX_LEN => {
                        tree.insert(index, value);
                        arr.insert(index, value);
                    }
                    1 => {
                        let index = index.min(n.saturating_sub(1));
                        let expected = (index < n).then(|| arr.remove(index));
                        assert_eq!(tree.remove(index), expected);
                    }
                    3 if n != 0 => {
                        let index = index.min(n - 1);
                        tree.modify(index, |_| value);
                        arr[index] = value;
                    }
                    4 => assert_eq!(tree.fold(l..r), arr[l..r]),
                    5 => {
                        tree.update(l..r, Some(value));
                        arr[l..r].fill(value);
                    }
                    6 => {
                        tree.reverse(l..r);
                        arr[l..r].reverse();
                    }
                    7 => {
                        tree.rotate_left(index);
                        arr.rotate_left(index);
                    }
                    8 => {
                        tree.rotate_right(index);
                        arr.rotate_right(index);
                    }
                    9 => {
                        let target = &arr[l..r];
                        assert_eq!(
                            tree.partition_point_acc(l, |agg| target.starts_with(agg)),
                            r
                        );
                        assert_eq!(tree.rpartition_point_acc(r, |agg| target.ends_with(agg)), l);
                        assert_eq!(
                            tree.partition_point_acc(l, |agg| agg.iter().all(|x| *x < value)),
                            arr[l..]
                                .iter()
                                .position(|x| *x >= value)
                                .map_or(n, |i| l + i),
                        );
                        assert_eq!(
                            tree.rpartition_point_acc(r, |agg| agg.iter().all(|x| *x < value)),
                            arr[..r]
                                .iter()
                                .rposition(|x| *x >= value)
                                .map_or(0, |i| i + 1),
                        );
                    }
                    _ => assert_eq!(tree.get(index), arr.get(index)),
                }
                assert_eq!((tree.len(), tree.is_empty()), (arr.len(), arr.is_empty()));
                assert_eq!(tree.fold(..), arr, "case {case}, step {step}");
            }
            while !arr.is_empty() {
                let index = match arr.len() % 3 {
                    0 => 0,
                    1 => arr.len() - 1,
                    _ if arr.len() > 2 => rng.random(1..arr.len() - 1),
                    _ => rng.random(0..arr.len()),
                };
                assert_eq!(tree.remove(index), Some(arr.remove(index)));
                assert_eq!(tree.fold(..), arr);
            }
            assert_eq!((tree.len(), tree.is_empty()), (0, true));
            assert_eq!(tree.get(0), None);
            assert_eq!(tree.remove(0), None);
            tree.update(.., Some(rng.random(-MAX_VALUE..=MAX_VALUE)));
            tree.reverse(..);
            tree.rotate_left(0);
            tree.rotate_right(0);
            assert_eq!(tree.fold(..), arr);
            assert_eq!(tree.partition_point_acc(0, |_| true), 0);
            assert_eq!(tree.rpartition_point_acc(0, |_| true), 0);
            for _ in 0..initial_len.max(2) {
                let index = match arr.len() % 3 {
                    0 => 0,
                    1 => arr.len(),
                    _ => rng.random(1..arr.len()),
                };
                let value = rng.random(-MAX_VALUE..=MAX_VALUE);
                tree.insert(index, value);
                arr.insert(index, value);
                assert_eq!(tree.fold(..), arr);
            }
            let first = rng.random(-MAX_VALUE..MAX_VALUE);
            let second = rng.random(first + 1..=MAX_VALUE);
            let split = rng.random(1..arr.len());
            let index = rng.random(0..arr.len());
            tree.modify(index, |_| first);
            arr[index] = first;
            assert_eq!(tree.get(index), arr.get(index));
            tree.update(.., Some(first));
            arr.fill(first);
            tree.update(split.., Some(second));
            arr[split..].fill(second);
            tree.reverse(..);
            arr.reverse();
            tree.update(.., None);
            assert_eq!(tree.fold(..), arr);
            let middle = arr.len() - split;
            for (l, r) in [
                (0, 0),
                (0, arr.len()),
                (middle, middle + 1),
                (middle - 1, middle + 1),
            ] {
                let target = &arr[l..r];
                assert_eq!(tree.fold(l..r), target);
                assert_eq!(
                    tree.partition_point_acc(l, |agg| target.starts_with(agg)),
                    r
                );
                assert_eq!(tree.rpartition_point_acc(r, |agg| target.ends_with(agg)), l);
            }
        }
    }

    #[test]
    fn split_and_append() {
        let mut rng = Xorshift::default();
        for n in 0..=128 {
            let mut values: Vec<_> = (0..n as i64).collect();
            let mut seq: ImplicitSplayTree<ConcatUpdate, BoxAllocator<_>> =
                values.iter().copied().collect();
            for k in 0..=n {
                let (l, r) = rng.random(WithEmptySegment(n));
                seq.reverse(l..r);
                values[l..r].reverse();
                let mut tail = seq.split_off(k);
                assert_eq!((seq.len(), tail.len()), (k, n - k));
                assert_eq!(seq.fold(..), values[..k]);
                assert_eq!(tail.fold(..), values[k..]);
                if k < n {
                    tail.update(..1, Some(k as i64));
                    values[k] = k as i64;
                }
                tail.reverse(..);
                values[k..].reverse();
                tail.append(&mut seq);
                assert!(seq.is_empty());
                values.rotate_left(k);
                seq = tail;
                assert_eq!(seq.fold(..), values);
            }
            seq.update(.., Some(1));
            let mut tail = seq.split_off(n / 2);
            assert_eq!(seq.fold(..), vec![1; n / 2]);
            seq.update(.., Some(2));
            tail.update(.., Some(3));
            seq.append(&mut tail);
            values[..n / 2].fill(2);
            values[n / 2..].fill(3);
            seq.reverse(..);
            assert!(seq.iter().rev().eq(&values));
            seq.push(99);
            assert_eq!(seq.pop(), Some(99));
            assert!(seq.iter().eq(values.iter().rev()));
            seq.clear();
            assert!(seq.is_empty());
            assert_eq!(seq.pop(), None);
            seq.push(42);
            assert_eq!(seq.get(0), Some(&42));
            assert!(seq.iter().eq([&42]));
        }
    }

    #[test]
    fn rearrange_ranges() {
        for n in 0..=6 {
            let mut values: Vec<_> = (0..n as i64).collect();
            let mut seq: ImplicitSplayTree<ConcatUpdate> = values.iter().copied().collect();
            for l in 0..=n {
                for r in l..=n {
                    for m in l..=r {
                        seq.swap_adjacent(l, m, r);
                        values[l..r].rotate_left(m - l);
                        assert_eq!(seq.fold(..), values);
                    }
                    for to in 0..=n - (r - l) {
                        seq.move_range(l..r, to);
                        let part: Vec<_> = values.drain(l..r).collect();
                        values.splice(to..to, part);
                        assert_eq!(seq.fold(..), values);
                    }
                }
            }
        }
    }
}
