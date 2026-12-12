use super::{
    Allocator, LazyMapAct, LazyMapMonoid, LazyMapMonoidWithKeyAct, MapAgg, MemoryPool,
    RangeBoundsExt, ReversibleMapMonoid, Xorshift,
    binary_search_tree::{
        BstDataAccess, BstDataMutRef, BstNode, BstRoot, BstSeeker, BstSpec, EqualSide,
        data::{self, LazyMapElement},
        node::WithNoParent,
        seeker::{SeekByAccCond, SeekByRaccCond, SeekBySize},
        split::{Split, Split3},
    },
};
use std::{
    cmp::Ordering,
    fmt::{self, Debug},
    marker::PhantomData,
    mem::{ManuallyDrop, replace},
    ops::{DerefMut, RangeBounds},
    ptr::NonNull,
};

type ImplicitTreapRoot<T> = BstRoot<ImplicitTreapSpec<T>>;
type ImplicitTreapNode<T> = BstNode<ImplicitTreapData<T>>;

pub struct ImplicitTreapSpec<T> {
    _marker: PhantomData<fn() -> T>,
}

pub struct ImplicitTreapData<T>
where
    T: LazyMapMonoid,
{
    priority: u64,
    value: LazyMapElement<T>,
    size: usize,
    rev: bool,
}

impl<T> Debug for ImplicitTreapData<T>
where
    T: LazyMapMonoid<Key: Debug>,
    MapAgg<T>: Debug,
    LazyMapAct<T>: Debug,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ImplicitTreapData")
            .field("priority", &self.priority)
            .field("value", &self.value)
            .field("size", &self.size)
            .field("rev", &self.rev)
            .finish()
    }
}

impl<T> BstDataAccess<data::marker::Size> for ImplicitTreapData<T>
where
    T: LazyMapMonoid,
{
    type Value = usize;

    fn bst_data(&self) -> &Self::Value {
        &self.size
    }

    fn bst_data_mut(&mut self) -> &mut Self::Value {
        &mut self.size
    }
}

impl<T> BstDataAccess<data::marker::LazyMap> for ImplicitTreapData<T>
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

impl<T> ImplicitTreapSpec<T>
where
    T: LazyMapMonoidWithKeyAct + ReversibleMapMonoid,
{
    fn update_act(mut node: BstDataMutRef<'_, Self>, act: &LazyMapAct<T>) {
        T::act_operate_assign(&mut node.data_mut().value.act, act);
        node.data_mut().value.key = T::act_key(&node.reborrow().into_data().value.key, act);
        if let Some(agg) = T::act_agg(&node.reborrow().into_data().value.agg, act) {
            node.data_mut().value.agg = agg;
        } else {
            Self::top_down(node.reborrow_datamut());
            Self::bottom_up(node);
        }
    }

    fn reverse(mut node: BstDataMutRef<'_, Self>) {
        node.swap_children();
        let data = node.data_mut();
        T::toggle(&mut data.value.agg);
        data.rev ^= true;
    }

    fn visit_range(
        mut node: BstDataMutRef<'_, Self>,
        l: usize,
        r: usize,
        update: bool,
        visit: &mut impl FnMut(BstDataMutRef<'_, Self>, bool),
    ) {
        if l == 0 && r >= node.reborrow().into_data().size {
            visit(node, true);
            return;
        }
        Self::top_down(node.reborrow_datamut());
        let mut mid = 0;
        if let Ok(left) = node.reborrow_datamut().left().descend() {
            mid = left.reborrow().into_data().size;
            if l < mid {
                Self::visit_range(left, l, r, update, visit);
            }
        }
        if l <= mid && mid < r {
            visit(node.reborrow_datamut(), false);
        }
        if mid + 1 < r
            && let Ok(right) = node.reborrow_datamut().right().descend()
        {
            Self::visit_range(right, l.saturating_sub(mid + 1), r - mid - 1, update, visit);
        }
        if update {
            Self::bottom_up(node);
        }
    }
}

impl<T> BstSpec for ImplicitTreapSpec<T>
where
    T: LazyMapMonoidWithKeyAct + ReversibleMapMonoid,
{
    type Parent = WithNoParent<Self::Data>;
    type Data = ImplicitTreapData<T>;

    fn top_down(mut node: BstDataMutRef<'_, Self>) {
        if !T::is_act_unit(&node.reborrow().into_data().value.act) {
            let act = replace(&mut node.data_mut().value.act, T::act_unit());
            if let Ok(left) = node.reborrow_datamut().left().descend() {
                Self::update_act(left, &act);
            }
            if let Ok(right) = node.reborrow_datamut().right().descend() {
                Self::update_act(right, &act);
            }
        }
        if node.reborrow().into_data().rev {
            node.data_mut().rev = false;
            if let Ok(left) = node.reborrow_datamut().left().descend() {
                Self::reverse(left);
            }
            if let Ok(right) = node.reborrow_datamut().right().descend() {
                Self::reverse(right);
            }
        }
    }

    fn bottom_up(mut node: BstDataMutRef<'_, Self>) {
        let mut agg = T::single_agg(&node.reborrow().into_data().value.key);
        let mut size = 1;
        if let Ok(left) = node.reborrow().left().descend() {
            let data = left.into_data();
            agg = T::agg_operate(&data.value.agg, &agg);
            size += data.size;
        }
        if let Ok(right) = node.reborrow().right().descend() {
            let data = right.into_data();
            agg = T::agg_operate(&agg, &data.value.agg);
            size += data.size;
        }
        let data = node.data_mut();
        data.value.agg = agg;
        data.size = size;
    }

    fn merge(
        left: Option<ImplicitTreapRoot<T>>,
        right: Option<ImplicitTreapRoot<T>>,
    ) -> Option<ImplicitTreapRoot<T>> {
        match (left, right) {
            (None, None) => None,
            (None, Some(node)) | (Some(node), None) => Some(node),
            (Some(mut left), Some(mut right)) => unsafe {
                if left.reborrow().into_data().priority > right.reborrow().into_data().priority {
                    Self::top_down(left.borrow_datamut());
                    let lr = left.borrow_mut().right().take();
                    let lr = Self::merge(lr, Some(right)).unwrap_unchecked();
                    left.borrow_mut().right().set(lr);
                    Self::bottom_up(left.borrow_datamut());
                    Some(left)
                } else {
                    Self::top_down(right.borrow_datamut());
                    let rl = right.borrow_mut().left().take();
                    let rl = Self::merge(Some(left), rl).unwrap_unchecked();
                    right.borrow_mut().left().set(rl);
                    Self::bottom_up(right.borrow_datamut());
                    Some(right)
                }
            },
        }
    }

    fn split<Seeker>(
        node: Option<ImplicitTreapRoot<T>>,
        mut seeker: Seeker,
        equal_side: EqualSide,
    ) -> (Option<ImplicitTreapRoot<T>>, Option<ImplicitTreapRoot<T>>)
    where
        Seeker: BstSeeker<Spec = Self>,
    {
        match node {
            None => (None, None),
            Some(mut node) => {
                Self::top_down(node.borrow_datamut());
                let ordering = seeker.bst_seek(node.reborrow());
                if equal_side.goes_left(ordering) {
                    unsafe {
                        let right = node.borrow_mut().right().take();
                        let (l, r) = if ordering == Ordering::Equal {
                            (None, right)
                        } else {
                            Self::split(right, seeker, equal_side)
                        };
                        if let Some(l) = l {
                            node.borrow_mut().right().set(l);
                        }
                        Self::bottom_up(node.borrow_datamut());
                        (Some(node), r)
                    }
                } else {
                    unsafe {
                        let left = node.borrow_mut().left().take();
                        let (l, r) = if ordering == Ordering::Equal {
                            (left, None)
                        } else {
                            Self::split(left, seeker, equal_side)
                        };
                        if let Some(r) = r {
                            node.borrow_mut().left().set(r);
                        }
                        Self::bottom_up(node.borrow_datamut());
                        (l, Some(node))
                    }
                }
            }
        }
    }
}

pub struct ImplicitTreap<T, A = MemoryPool<ImplicitTreapNode<T>>>
where
    T: LazyMapMonoidWithKeyAct + ReversibleMapMonoid,
    A: Allocator<ImplicitTreapNode<T>>,
{
    root: Option<ImplicitTreapRoot<T>>,
    length: usize,
    rng: Xorshift,
    allocator: ManuallyDrop<A>,
    _marker: PhantomData<fn() -> T>,
}

impl<T, A> Default for ImplicitTreap<T, A>
where
    T: LazyMapMonoidWithKeyAct + ReversibleMapMonoid,
    A: Allocator<ImplicitTreapNode<T>> + Default,
{
    fn default() -> Self {
        Self {
            root: None,
            length: 0,
            rng: Xorshift::new(),
            allocator: ManuallyDrop::new(A::default()),
            _marker: PhantomData,
        }
    }
}

impl<T, A> Drop for ImplicitTreap<T, A>
where
    T: LazyMapMonoidWithKeyAct + ReversibleMapMonoid,
    A: Allocator<ImplicitTreapNode<T>>,
{
    fn drop(&mut self) {
        unsafe {
            if let Some(root) = self.root.take() {
                root.into_dying().drop_all(self.allocator.deref_mut());
            }
            ManuallyDrop::drop(&mut self.allocator);
        }
    }
}

impl<T> ImplicitTreap<T>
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
            rng: Xorshift::new(),
            allocator: ManuallyDrop::new(MemoryPool::with_capacity(capacity)),
            _marker: PhantomData,
        }
    }
}

impl<T, A> ImplicitTreap<T, A>
where
    T: LazyMapMonoidWithKeyAct + ReversibleMapMonoid,
    A: Allocator<ImplicitTreapNode<T>>,
{
    pub fn with_rng(mut self, rng: Xorshift) -> Self {
        self.rng = rng;
        self
    }

    fn node(&mut self, key: T::Key) -> ImplicitTreapRoot<T> {
        unsafe {
            BstRoot::from_data(
                ImplicitTreapData {
                    priority: self.rng.rand64(),
                    value: LazyMapElement::from_key(key),
                    size: 1,
                    rev: false,
                },
                self.allocator.deref_mut(),
            )
        }
    }

    fn build<I>(&mut self, iter: I) -> (Option<ImplicitTreapRoot<T>>, usize)
    where
        I: IntoIterator<Item = T::Key>,
    {
        let mut stack = vec![];
        let mut len = 0;
        for key in iter {
            let mut cur = self.node(key).node;
            let mut left = None;
            unsafe {
                while stack
                    .last()
                    .is_some_and(|node: &NonNull<ImplicitTreapNode<T>>| {
                        node.as_ref().data.priority < cur.as_ref().data.priority
                    })
                {
                    left = stack.pop();
                }
                cur.as_mut().child[0] = left;
                if let Some(parent) = stack.last_mut() {
                    parent.as_mut().child[1] = Some(cur);
                }
            }
            stack.push(cur);
            len += 1;
        }
        let root = stack
            .first()
            .copied()
            .map(|node| unsafe { BstRoot::new_unchecked(node) });
        if let Some(mut root) = root {
            Self::build_bottom_up(root.borrow_datamut());
            (Some(root), len)
        } else {
            (None, len)
        }
    }

    fn build_bottom_up(mut node: BstDataMutRef<'_, ImplicitTreapSpec<T>>) {
        if let Ok(left) = node.reborrow_datamut().left().descend() {
            Self::build_bottom_up(left);
        }
        if let Ok(right) = node.reborrow_datamut().right().descend() {
            Self::build_bottom_up(right);
        }
        ImplicitTreapSpec::<T>::bottom_up(node);
    }

    pub fn len(&self) -> usize {
        self.length
    }

    pub fn is_empty(&self) -> bool {
        self.length == 0
    }

    pub fn update<R>(&mut self, range: R, x: LazyMapAct<T>)
    where
        R: RangeBounds<usize>,
    {
        if !T::is_act_unit(&x) {
            self.visit_range(range, true, |mut node, whole| {
                if whole {
                    ImplicitTreapSpec::<T>::update_act(node, &x);
                } else {
                    let value = &mut node.data_mut().value;
                    value.key = T::act_key(&value.key, &x);
                }
            });
        }
    }

    pub fn fold<R>(&mut self, range: R) -> MapAgg<T>
    where
        R: RangeBounds<usize>,
    {
        let mut agg = T::agg_unit();
        self.visit_range(range, false, |node, whole| {
            let value = &node.reborrow().into_data().value;
            if whole {
                T::agg_operate_assign(&mut agg, &value.agg);
            } else {
                agg = T::agg_operate_key(&agg, &value.key);
            }
        });
        agg
    }

    pub fn reverse<R>(&mut self, range: R)
    where
        R: RangeBounds<usize>,
    {
        let mut split = Split3::seek_by_size(&mut self.root, range);
        if let Some(root) = split.mid_datamut() {
            ImplicitTreapSpec::<T>::reverse(root);
        }
    }

    pub fn get(&mut self, index: usize) -> Option<&T::Key> {
        if index >= self.length {
            return None;
        }
        let split = Split3::seek_by_size(&mut self.root, index..=index);
        let node = split.mid()?.node;
        drop(split);
        Some(unsafe { &(*node.as_ptr()).data.value.key })
    }

    pub fn modify<F>(&mut self, index: usize, f: F)
    where
        F: FnOnce(&T::Key) -> T::Key,
    {
        assert!(index < self.length);
        let mut split = Split3::seek_by_size(&mut self.root, index..=index);
        let mut node = split.mid_datamut().unwrap();
        ImplicitTreapSpec::<T>::top_down(node.reborrow_datamut());
        {
            let data = node.data_mut();
            data.value.key = f(&data.value.key);
        }
        ImplicitTreapSpec::<T>::bottom_up(node);
    }

    pub fn insert(&mut self, index: usize, x: T::Key) {
        assert!(index <= self.length);
        let node = self.node(x);
        if index == 0 {
            self.root = ImplicitTreapSpec::<T>::merge(Some(node), self.root.take());
        } else if index == self.length {
            self.root = ImplicitTreapSpec::<T>::merge(self.root.take(), Some(node));
        } else {
            let mut node = Some(node);
            let mut split = Split::new(&mut self.root, SeekBySize::new(index), EqualSide::Right);
            split.manually_merge(|left, right| {
                ImplicitTreapSpec::<T>::merge(
                    ImplicitTreapSpec::<T>::merge(left, node.take()),
                    right,
                )
            });
        }
        self.length += 1;
    }

    pub fn remove(&mut self, index: usize) -> Option<T::Key> {
        if index >= self.length {
            return None;
        }
        let mid;
        if index == 0 {
            let (left, right) = ImplicitTreapSpec::<T>::split(
                self.root.take(),
                SeekBySize::new(1),
                EqualSide::Right,
            );
            mid = left;
            self.root = right;
        } else if index + 1 == self.length {
            let (left, right) = ImplicitTreapSpec::<T>::split(
                self.root.take(),
                SeekBySize::new(index),
                EqualSide::Right,
            );
            mid = right;
            self.root = left;
        } else {
            let (left, rest) = ImplicitTreapSpec::<T>::split(
                self.root.take(),
                SeekBySize::new(index),
                EqualSide::Right,
            );
            let (middle, right) =
                ImplicitTreapSpec::<T>::split(rest, SeekBySize::new(1), EqualSide::Right);
            mid = middle;
            self.root = ImplicitTreapSpec::<T>::merge(left, right);
        }
        self.length -= 1;
        let mut node = mid.unwrap();
        ImplicitTreapSpec::<T>::top_down(node.borrow_datamut());
        let data = unsafe { node.into_dying().into_data(self.allocator.deref_mut()) };
        Some(data.value.key)
    }

    pub fn partition_point_acc<F>(&mut self, left: usize, mut pred: F) -> usize
    where
        F: FnMut(&MapAgg<T>) -> bool,
    {
        let mut split3 = Split3::seek_by_size(&mut self.root, left..);
        let front_size = split3
            .left()
            .map(|node| node.into_data().size)
            .unwrap_or_default();
        let split = split3.split_mid(SeekByAccCond::new(|acc| !pred(acc)), EqualSide::Right);
        let index = split
            .left()
            .map(|node| node.into_data().size)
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
            .map(|node| node.into_data().size)
            .unwrap_or_default()
    }

    pub fn rotate_left(&mut self, mid: usize) {
        assert!(mid <= self.length);
        if mid == 0 || mid == self.length {
            return;
        }
        let (left, right) =
            ImplicitTreapSpec::<T>::split(self.root.take(), SeekBySize::new(mid), EqualSide::Right);
        self.root = ImplicitTreapSpec::<T>::merge(right, left);
    }

    pub fn rotate_right(&mut self, k: usize) {
        assert!(k <= self.length);
        self.rotate_left(self.length - k);
    }

    fn visit_range<R>(
        &mut self,
        range: R,
        update: bool,
        mut visit: impl FnMut(BstDataMutRef<'_, ImplicitTreapSpec<T>>, bool),
    ) where
        R: RangeBounds<usize>,
    {
        let l = range.start_bound_included_bounded(0).unwrap_or(self.length);
        let r = range
            .end_bound_excluded_bounded(self.length)
            .unwrap_or(self.length);
        if l < r {
            let root = self.root.as_mut().unwrap().borrow_datamut();
            ImplicitTreapSpec::visit_range(root, l, r, update, &mut visit);
        }
    }
}

impl<T, A> Extend<T::Key> for ImplicitTreap<T, A>
where
    T: LazyMapMonoidWithKeyAct + ReversibleMapMonoid,
    A: Allocator<ImplicitTreapNode<T>>,
{
    fn extend<I>(&mut self, iter: I)
    where
        I: IntoIterator<Item = T::Key>,
    {
        let (root, len) = self.build(iter);
        self.root = ImplicitTreapSpec::<T>::merge(self.root.take(), root);
        self.length += len;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        algebra::{RangeChminChmaxAdd, RangeSumRangeChminChmaxAdd},
        num::Saturating,
        tools::{
            NotEmptySegment, WithEmptySegment, Xorshift,
            testutil::{ConcatUpdate, sequence_cases},
        },
    };
    use std::ops::Bound::{Excluded, Included, Unbounded};

    #[test]
    fn test_implicit_treap_range_sum_chmin_chmax_add() {
        const N: usize = 1_000;
        const Q: usize = 20_000;
        const A: i64 = 1_000;

        let mut rng = Xorshift::default();
        let mut arr: Vec<_> = (0..N).map(|_| Saturating(rng.random(0..=A))).collect();
        let mut treap = ImplicitTreap::<RangeSumRangeChminChmaxAdd<_>>::with_capacity(N + Q)
            .with_rng(Xorshift::default());
        treap.extend(arr.iter().copied());

        assert_eq!(
            Saturating(0),
            ImplicitTreap::<RangeSumRangeChminChmaxAdd<Saturating<i64>>>::new()
                .fold(..)
                .sum
        );
        assert_eq!(None, treap.remove(N));
        assert_eq!(None, treap.get(N));

        for _ in 0..Q {
            assert_eq!(arr.len(), treap.len());
            assert_eq!(arr.is_empty(), treap.is_empty());
            match rng.random(0..10) {
                0 if arr.len() < N * 2 => {
                    let i = rng.random(0..=arr.len());
                    let x = Saturating(rng.random(0..=A));
                    treap.insert(i, x);
                    arr.insert(i, x);
                }
                1 if !arr.is_empty() => {
                    let i = rng.random(0..arr.len());
                    assert_eq!(arr.remove(i), treap.remove(i).unwrap());
                }
                2 if !arr.is_empty() => {
                    let (l, r) = rng.random(NotEmptySegment(arr.len()));
                    assert_eq!(
                        arr[l..r].iter().copied().sum::<Saturating<i64>>(),
                        treap.fold(l..r).sum
                    );
                }
                3 if !arr.is_empty() => {
                    let (l, r) = rng.random(NotEmptySegment(arr.len()));
                    match rng.random(0..3) {
                        0 => {
                            let x = Saturating(rng.random(0..=A));
                            treap.update(l..r, RangeChminChmaxAdd::chmin(x));
                            arr[l..r].iter_mut().for_each(|a| *a = (*a).min(x));
                        }
                        1 => {
                            let x = Saturating(rng.random(0..=A));
                            treap.update(l..r, RangeChminChmaxAdd::chmax(x));
                            arr[l..r].iter_mut().for_each(|a| *a = (*a).max(x));
                        }
                        _ => {
                            let x = Saturating(rng.random(0..=A));
                            treap.update(l..r, RangeChminChmaxAdd::add(x));
                            arr[l..r].iter_mut().for_each(|a| *a += x);
                        }
                    }
                }
                4 if !arr.is_empty() => {
                    let (l, r) = rng.random(NotEmptySegment(arr.len()));
                    treap.reverse(l..r);
                    arr[l..r].reverse();
                }
                5 if !arr.is_empty() => {
                    let left = rng.random(0..=arr.len());
                    let sum = arr[left..].iter().copied().sum::<Saturating<i64>>();
                    let x = Saturating(rng.random(1..=sum.0.saturating_add(A)));
                    assert_eq!(
                        treap.partition_point_acc(left, |acc| acc.sum < x),
                        arr[left..]
                            .iter()
                            .scan(Saturating(0), |acc, &a| {
                                *acc += a;
                                Some(*acc)
                            })
                            .position(|acc| acc >= x)
                            .map_or(arr.len(), |i| i + left),
                    );
                }
                6 if !arr.is_empty() => {
                    let right = rng.random(0..=arr.len());
                    let sum = arr[..right].iter().copied().sum::<Saturating<i64>>();
                    let x = Saturating(rng.random(1..=sum.0.saturating_add(A)));
                    assert_eq!(
                        treap.rpartition_point_acc(right, |acc| acc.sum < x),
                        arr[..right]
                            .iter()
                            .rev()
                            .scan(Saturating(0), |acc, &a| {
                                *acc += a;
                                Some(*acc)
                            })
                            .position(|acc| acc >= x)
                            .map_or(0, |i| right - i),
                    );
                }
                7 => {
                    let i = rng.random(0..=arr.len());
                    treap.rotate_left(i);
                    arr.rotate_left(i);
                }
                8 => {
                    let i = rng.random(0..=arr.len());
                    treap.rotate_right(i);
                    arr.rotate_right(i);
                }
                _ if !arr.is_empty() => {
                    let i = rng.random(0..arr.len());
                    if rng.random(0..2) == 0 {
                        assert_eq!(arr.get(i), treap.get(i));
                    } else {
                        let x = Saturating(rng.random(0..=A));
                        treap.modify(i, |_| x);
                        arr[i] = x;
                    }
                }
                _ => {}
            }
        }
    }

    #[test]
    fn test_implicit_treap_sequence() {
        const MAX_LEN: usize = 1024;
        const MAX_VALUE: i64 = 1_000_000_000;
        let mut input_rng = Xorshift::default();
        let mut rng = Xorshift::default();
        for (case, mut arr) in
            sequence_cases(&mut input_rng, -MAX_VALUE..=MAX_VALUE, 0..=MAX_LEN).enumerate()
        {
            let initial_len = arr.len();
            let mut tree = ImplicitTreap::<ConcatUpdate>::new().with_rng(Xorshift::default());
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
            tree.reverse(..=middle);
            arr[..=middle].reverse();
            assert_eq!(tree.fold((Excluded(0), Included(middle))), arr[1..=middle]);
            tree.update(middle..=usize::MAX, Some(first));
            arr[middle..].fill(first);
            assert_eq!(tree.fold(..=usize::MAX), arr);
            assert!(tree.fold((Excluded(usize::MAX), Unbounded)).is_empty());
        }
    }
}
