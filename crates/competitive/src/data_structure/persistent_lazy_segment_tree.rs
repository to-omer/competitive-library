use super::{
    Accumulate, Group, LazyMapAct, LazyMapMonoid, MapAgg, MapMonoid, Monoid, RangeBoundsExt,
    StaticRangeProduct,
};
use std::{
    fmt::{self, Debug, Formatter},
    ops::{Range, RangeBounds},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[must_use]
pub struct PersistentLazySegmentTreeVersion {
    index: usize,
    len: usize,
}

impl PersistentLazySegmentTreeVersion {
    pub fn len(self) -> usize {
        self.len
    }
    pub fn is_empty(self) -> bool {
        self.len == 0
    }
}

/// Persistent range actions, splits, concatenation and copies between versions.
/// A version belongs to the tree that created it. The initial length plus the
/// number of allocated nodes must fit in u32. Version lengths may reach usize::MAX.
/// Use `PersistentSegmentTree` for point updates alone. Actions must be defined on every aggregate.
pub struct PersistentLazySegmentTree<M, I = StaticRangeProduct<<M as MapMonoid>::AggMonoid>>
where
    M: LazyMapMonoid,
{
    len: usize,
    initial: I,
    roots: Vec<Edge<LazyMapAct<M>>>,
    // AVL height fits in seven bits. The high bit marks a subtree containing
    // midpoint splits, which the outer AVL tree treats as indivisible leaves.
    ranks: Vec<u8>,
    nodes: Vec<Node<MapAgg<M>, LazyMapAct<M>>>,
}

impl<M, I> Debug for PersistentLazySegmentTree<M, I>
where
    M: LazyMapMonoid,
{
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.debug_struct("PersistentLazySegmentTree")
            .field("len", &self.len)
            .field("versions", &self.roots.len())
            .finish()
    }
}

impl<M> PersistentLazySegmentTree<M>
where
    M: LazyMapMonoid,
{
    /// Fills with the aggregate identity. Use `from_keys` for length-dependent aggregates.
    pub fn new(len: usize) -> Self {
        Self::from_vec(vec![M::agg_unit(); len])
    }

    pub fn from_keys(keys: impl ExactSizeIterator<Item = M::Key>) -> Self {
        Self::from_vec(keys.map(|key| M::single_agg(&key)).collect())
    }

    pub fn from_vec(values: Vec<MapAgg<M>>) -> Self {
        Self::build(values.len(), StaticRangeProduct::new(values))
    }

    /// Use prefix products for invertible aggregates, saving space and initial range lookups.
    pub fn from_group_keys(
        keys: impl ExactSizeIterator<Item = M::Key>,
    ) -> PersistentLazySegmentTree<M, Accumulate<M::AggMonoid>>
    where
        M::AggMonoid: Group,
    {
        PersistentLazySegmentTree::build(keys.len(), keys.map(|key| M::single_agg(&key)).collect())
    }

    /// Skips preprocessing when the initial product on [l, r) is known directly.
    pub fn with_initial<F>(len: usize, initial: F) -> PersistentLazySegmentTree<M, F>
    where
        F: Fn(usize, usize) -> MapAgg<M>,
    {
        PersistentLazySegmentTree::build(len, initial)
    }
}

impl<M, I> PersistentLazySegmentTree<M, I>
where
    M: LazyMapMonoid,
    I: InitialProduct<MapAgg<M>>,
{
    fn build(len: usize, initial: I) -> Self {
        const {
            assert!(
                M::PUSH.is_none(),
                "persistent updates require actions on every aggregate"
            )
        };
        assert!(len < u32::MAX as usize);
        let base = Edge {
            id: 0,
            act: M::act_unit(),
        };
        Self {
            len,
            initial,
            roots: vec![base],
            ranks: Vec::new(),
            nodes: Vec::new(),
        }
    }

    pub fn base(&self) -> PersistentLazySegmentTreeVersion {
        PersistentLazySegmentTreeVersion {
            index: 0,
            len: self.len,
        }
    }

    pub fn split_at(
        &mut self,
        version: PersistentLazySegmentTreeVersion,
        at: usize,
    ) -> (
        PersistentLazySegmentTreeVersion,
        PersistentLazySegmentTreeVersion,
    ) {
        let n = version.len;
        assert!(at <= n);
        let root = self.roots[version.index].clone();
        let (left, right) = self.cut(root, 0, n, at);
        (self.save(left, at), self.save(right, n - at))
    }

    pub fn concat(
        &mut self,
        left: PersistentLazySegmentTreeVersion,
        right: PersistentLazySegmentTreeVersion,
    ) -> PersistentLazySegmentTreeVersion {
        if left.is_empty() {
            return right;
        }
        if right.is_empty() {
            return left;
        }
        let len = left.len.checked_add(right.len).expect("length overflow");
        let root = self.join(
            self.roots[left.index].clone(),
            self.roots[right.index].clone(),
            0,
            left.len,
            len,
        );
        self.save(root, len)
    }

    pub fn update<R>(
        &mut self,
        version: PersistentLazySegmentTreeVersion,
        range: R,
        act: LazyMapAct<M>,
    ) -> PersistentLazySegmentTreeVersion
    where
        R: RangeBounds<usize>,
    {
        let range = range
            .to_range_bounded(0, version.len)
            .expect("invalid range");
        if range.is_empty() || M::is_act_unit(&act) {
            return version;
        }
        self.apply_version(version, range, |x| Self::mapped(x, &act))
    }

    /// Copies the same indices from src. Unbounded ranges end at the shorter length.
    pub fn copy_range<R>(
        &mut self,
        dst: PersistentLazySegmentTreeVersion,
        src: PersistentLazySegmentTreeVersion,
        range: R,
    ) -> PersistentLazySegmentTreeVersion
    where
        R: RangeBounds<usize>,
    {
        let range = range
            .to_range_bounded(0, dst.len.min(src.len))
            .expect("invalid range");
        if range.is_empty() || dst == src {
            return dst;
        }
        let y = self.roots[src.index].clone();
        let root = if dst.len == src.len
            && self.align(dst)
            && matches!(self.rank(&y), 0..=ALIGN_HEIGHT | MIDPOINT)
        {
            self.aligned_copy(self.roots[dst.index].clone(), y, 0, dst.len, &range)
        } else {
            let root = self.slice(y, 0, src.len, range.start, range.end);
            self.replace(dst, &range, root)
        };
        self.save(root, dst.len)
    }

    pub fn set(
        &mut self,
        version: PersistentLazySegmentTreeVersion,
        index: usize,
        value: MapAgg<M>,
    ) -> PersistentLazySegmentTreeVersion {
        assert!(index < version.len);
        let leaf = Edge {
            id: self.next_id(),
            act: M::act_unit(),
        };
        self.ranks.push(0);
        self.nodes.push(Node {
            children: [self.roots[0].clone(), self.roots[0].clone()],
            mid: 0,
            value,
        });
        self.apply_version(version, index..index + 1, |_| leaf.clone())
    }

    pub fn fold<R>(&self, version: PersistentLazySegmentTreeVersion, range: R) -> MapAgg<M>
    where
        R: RangeBounds<usize>,
    {
        let range = range
            .to_range_bounded(0, version.len)
            .expect("invalid range");
        if range.is_empty() {
            return M::agg_unit();
        }
        self.query(
            &self.roots[version.index],
            0,
            version.len,
            range.start,
            range.end,
        )
    }

    pub fn get(&self, version: PersistentLazySegmentTreeVersion, index: usize) -> MapAgg<M> {
        self.fold(version, index..=index)
    }

    pub fn fold_all(&self, version: PersistentLazySegmentTreeVersion) -> MapAgg<M> {
        self.fold(version, ..)
    }

    pub fn partition_point_acc<P>(
        &self,
        version: PersistentLazySegmentTreeVersion,
        left: usize,
        mut pred: P,
    ) -> (usize, MapAgg<M>)
    where
        P: FnMut(&MapAgg<M>) -> bool,
    {
        let mut acc = M::agg_unit();
        let pos = self.partition::<false, _>(
            self.roots[version.index].clone(),
            0..version.len,
            left,
            &mut acc,
            &mut pred,
        );
        (pos.unwrap_or(version.len), acc)
    }

    pub fn rpartition_point_acc<P>(
        &self,
        version: PersistentLazySegmentTreeVersion,
        right: usize,
        mut pred: P,
    ) -> (usize, MapAgg<M>)
    where
        P: FnMut(&MapAgg<M>) -> bool,
    {
        let mut acc = M::agg_unit();
        let pos = self.partition::<true, _>(
            self.roots[version.index].clone(),
            0..version.len,
            right,
            &mut acc,
            &mut pred,
        );
        (pos.unwrap_or(0), acc)
    }

    fn save(&mut self, root: Edge<LazyMapAct<M>>, len: usize) -> PersistentLazySegmentTreeVersion {
        let version = PersistentLazySegmentTreeVersion {
            index: self.roots.len(),
            len,
        };
        self.roots.push(root);
        version
    }

    // Only a small AVL tree can enter a midpoint tree. After a split or join,
    // an AVL branch above any midpoint tree stays outside it.
    fn align(&self, version: PersistentLazySegmentTreeVersion) -> bool {
        if version.index + 1 != self.roots.len() {
            return false;
        }
        let root = &self.roots[version.index];
        match self.rank(root) {
            MIDPOINT => true,
            ALIGN_HEIGHT => {
                // At height four both children are branches. Keep clustered
                // edits in the AVL tree to avoid long paths of empty splits.
                let node = &self.nodes[!root.id as usize];
                let [left, right] = node
                    .children
                    .each_ref()
                    .map(|x| self.nodes[!x.id as usize].mid);
                node.mid - left + right >= version.len / 8
            }
            _ => false,
        }
    }

    fn apply_version<F>(
        &mut self,
        version: PersistentLazySegmentTreeVersion,
        range: Range<usize>,
        act: F,
    ) -> PersistentLazySegmentTreeVersion
    where
        F: Fn(Edge<LazyMapAct<M>>) -> Edge<LazyMapAct<M>>,
    {
        let x = self.roots[version.index].clone();
        let root = if self.align(version) {
            self.apply::<true, _>(x, 0, version.len, &range, &act)
        } else {
            self.apply::<false, _>(x, 0, version.len, &range, &act)
        };
        self.save(root, version.len)
    }

    #[inline]
    fn bisect(
        &mut self,
        x: Edge<LazyMapAct<M>>,
        l: usize,
        r: usize,
    ) -> (Edge<LazyMapAct<M>>, usize, Edge<LazyMapAct<M>>) {
        let m = l.midpoint(r);
        if x.id as usize > self.len && self.nodes[!x.id as usize].mid != m - l {
            let (a, b) = self.cut(x, l, r, m);
            (a, m, b)
        } else {
            self.children(x, l, r)
        }
    }

    fn children(
        &self,
        x: Edge<LazyMapAct<M>>,
        l: usize,
        r: usize,
    ) -> (Edge<LazyMapAct<M>>, usize, Edge<LazyMapAct<M>>) {
        if x.id as usize <= self.len {
            let m = l.midpoint(r);
            let mut right = x.clone();
            right.id += (m - l) as u32;
            (x, m, right)
        } else {
            self.split(l, x)
        }
    }

    fn aligned_copy(
        &mut self,
        x: Edge<LazyMapAct<M>>,
        y: Edge<LazyMapAct<M>>,
        l: usize,
        r: usize,
        range: &Range<usize>,
    ) -> Edge<LazyMapAct<M>> {
        if range.start <= l && r <= range.end {
            return y;
        }
        if x.id == y.id && x.act == y.act {
            return x;
        }
        if x.id as usize <= self.len && y.id as usize <= self.len {
            let mut middle = y;
            middle.id += range.start.saturating_sub(l) as u32;
            return self.splice_initial(x, l, r, range, middle);
        }
        let (mut a, m, mut b) = self.bisect(x, l, r);
        let (c, _, d) = self.bisect(y, l, r);
        if range.start < m {
            a = self.aligned_copy(a, c, l, m, range);
        }
        if m < range.end {
            b = self.aligned_copy(b, d, m, r, range);
        }
        self.node(a, b, l, m, r, MIDPOINT)
    }

    fn replace(
        &mut self,
        version: PersistentLazySegmentTreeVersion,
        range: &Range<usize>,
        mut root: Edge<LazyMapAct<M>>,
    ) -> Edge<LazyMapAct<M>> {
        let old = self.roots[version.index].clone();
        if range.start > 0 {
            let prefix = self.slice(old.clone(), 0, version.len, 0, range.start);
            root = self.join(prefix, root, 0, range.start, range.end);
        }
        if range.end < version.len {
            let suffix = self.slice(old, 0, version.len, range.end, version.len);
            root = self.join(root, suffix, 0, range.end, version.len);
        }
        root
    }

    #[inline]
    fn mapped(mut x: Edge<LazyMapAct<M>>, act: &LazyMapAct<M>) -> Edge<LazyMapAct<M>> {
        M::act_operate_assign(&mut x.act, act);
        x
    }

    #[inline]
    fn next_id(&self) -> u32 {
        assert!(self.nodes.len() + self.len < u32::MAX as usize);
        !(self.nodes.len() as u32)
    }

    #[inline]
    fn value(&self, x: &Edge<LazyMapAct<M>>, l: usize, r: usize) -> MapAgg<M> {
        if x.id as usize <= self.len {
            let start = x.id as usize;
            M::act_agg(&self.initial.product(start, start + (r - l)), &x.act)
        } else {
            M::act_agg(&self.nodes[!x.id as usize].value, &x.act)
        }
        .expect("partial action")
    }

    #[inline]
    fn split(
        &self,
        start: usize,
        x: Edge<LazyMapAct<M>>,
    ) -> (Edge<LazyMapAct<M>>, usize, Edge<LazyMapAct<M>>) {
        let node = &self.nodes[!x.id as usize];
        let [mut a, mut b] = node.children.clone();
        if !M::is_act_unit(&x.act) {
            a = Self::mapped(a, &x.act);
            b = Self::mapped(b, &x.act);
        }
        (a, start + node.mid, b)
    }

    #[inline]
    fn rank(&self, x: &Edge<LazyMapAct<M>>) -> u8 {
        if x.id as usize <= self.len {
            0
        } else {
            self.ranks[!x.id as usize]
        }
    }

    #[inline]
    fn height(&self, x: &Edge<LazyMapAct<M>>) -> u8 {
        self.rank(x) & !MIDPOINT
    }

    #[inline]
    fn branch(
        &mut self,
        a: Edge<LazyMapAct<M>>,
        b: Edge<LazyMapAct<M>>,
        l: usize,
        m: usize,
        r: usize,
    ) -> Edge<LazyMapAct<M>> {
        let (x, y) = (self.rank(&a), self.rank(&b));
        let height = (x & !MIDPOINT).max(y & !MIDPOINT) + 1;
        self.node(a, b, l, m, r, height | ((x | y) & MIDPOINT))
    }

    #[inline]
    fn node(
        &mut self,
        a: Edge<LazyMapAct<M>>,
        b: Edge<LazyMapAct<M>>,
        l: usize,
        m: usize,
        r: usize,
        rank: u8,
    ) -> Edge<LazyMapAct<M>> {
        let value = M::agg_operate(&self.value(&a, l, m), &self.value(&b, m, r));
        let id = self.next_id();
        self.ranks.push(rank);
        self.nodes.push(Node {
            children: [a, b],
            mid: m - l,
            value,
        });
        Edge {
            id,
            act: M::act_unit(),
        }
    }

    fn join(
        &mut self,
        a: Edge<LazyMapAct<M>>,
        b: Edge<LazyMapAct<M>>,
        l: usize,
        m: usize,
        r: usize,
    ) -> Edge<LazyMapAct<M>> {
        // Adjacent pieces of the same original slice need no new branch.
        if a.id as usize <= self.len
            && b.id as usize <= self.len
            && a.id as usize + (m - l) == b.id as usize
            && a.act == b.act
        {
            return a;
        }
        let ha = self.height(&a);
        let hb = self.height(&b);
        if ha > hb + 1 {
            let (first, p, rest) = self.split(l, a);
            let tail = self.join(rest, b, p, m, r);
            if self.height(&tail) > self.height(&first) + 1 {
                let (x, q, last) = self.split(p, tail);
                if self.height(&x) > self.height(&last) {
                    let (u, t, v) = self.split(p, x);
                    let head = self.branch(first, u, l, p, t);
                    let tail = self.branch(v, last, t, q, r);
                    return self.branch(head, tail, l, t, r);
                }
                let head = self.branch(first, x, l, p, q);
                return self.branch(head, last, l, q, r);
            }
            self.branch(first, tail, l, p, r)
        } else if hb > ha + 1 {
            let (rest, p, last) = self.split(m, b);
            let head = self.join(a, rest, l, m, p);
            if self.height(&head) > self.height(&last) + 1 {
                let (first, q, x) = self.split(l, head);
                if self.height(&x) > self.height(&first) {
                    let (u, t, v) = self.split(q, x);
                    let head = self.branch(first, u, l, q, t);
                    let tail = self.branch(v, last, t, p, r);
                    return self.branch(head, tail, l, t, r);
                }
                let tail = self.branch(x, last, q, p, r);
                return self.branch(first, tail, l, q, r);
            }
            self.branch(head, last, l, p, r)
        } else {
            self.branch(a, b, l, m, r)
        }
    }

    fn apply<const ALIGNED: bool, F>(
        &mut self,
        x: Edge<LazyMapAct<M>>,
        l: usize,
        r: usize,
        range: &Range<usize>,
        act: &F,
    ) -> Edge<LazyMapAct<M>>
    where
        F: Fn(Edge<LazyMapAct<M>>) -> Edge<LazyMapAct<M>>,
    {
        if range.start <= l && r <= range.end {
            return act(x);
        }
        if x.id as usize <= self.len {
            let mut middle = x.clone();
            middle.id += range.start.saturating_sub(l) as u32;
            return self.splice_initial(x, l, r, range, act(middle));
        }
        let (mut a, m, mut b) = if ALIGNED {
            self.bisect(x, l, r)
        } else {
            self.split(l, x)
        };
        if range.start < m {
            a = self.apply::<ALIGNED, _>(a, l, m, range, act);
        }
        if m < range.end {
            b = self.apply::<ALIGNED, _>(b, m, r, range, act);
        }
        if ALIGNED {
            self.node(a, b, l, m, r, MIDPOINT)
        } else {
            self.join(a, b, l, m, r)
        }
    }

    // Untouched slices need at most the two new boundaries, even during a copy chain.
    fn splice_initial(
        &mut self,
        x: Edge<LazyMapAct<M>>,
        l: usize,
        r: usize,
        range: &Range<usize>,
        mut y: Edge<LazyMapAct<M>>,
    ) -> Edge<LazyMapAct<M>> {
        if l < range.start {
            y = self.branch(x.clone(), y, l, range.start, range.end.min(r));
        }
        if range.end < r {
            let mut suffix = x;
            suffix.id += (range.end - l) as u32;
            y = self.branch(y, suffix, l, range.end, r);
        }
        y
    }

    fn cut(
        &mut self,
        x: Edge<LazyMapAct<M>>,
        l: usize,
        r: usize,
        at: usize,
    ) -> (Edge<LazyMapAct<M>>, Edge<LazyMapAct<M>>) {
        if at == l {
            return (self.roots[0].clone(), x);
        }
        if at == r {
            return (x, self.roots[0].clone());
        }
        if x.id as usize <= self.len {
            let mut right = x.clone();
            right.id += (at - l) as u32;
            return (x, right);
        }
        let (a, m, b) = self.split(l, x);
        if at < m {
            let (left, tail) = self.cut(a, l, m, at);
            (left, self.join(tail, b, at, m, r))
        } else if at > m {
            let (head, right) = self.cut(b, m, r, at);
            (self.join(a, head, l, m, at), right)
        } else {
            (a, b)
        }
    }

    fn slice(
        &mut self,
        x: Edge<LazyMapAct<M>>,
        l: usize,
        r: usize,
        from: usize,
        to: usize,
    ) -> Edge<LazyMapAct<M>> {
        if x.id as usize <= self.len {
            let mut x = x;
            x.id += (from - l) as u32;
            return x;
        }
        if l == from && r == to {
            return x;
        }
        let (a, m, b) = self.split(l, x);
        if to <= m {
            return self.slice(a, l, m, from, to);
        }
        if m <= from {
            return self.slice(b, m, r, from, to);
        }
        let a = self.slice(a, l, m, from, m);
        let b = self.slice(b, m, r, m, to);
        self.join(a, b, from, m, to)
    }

    fn query(
        &self,
        x: &Edge<LazyMapAct<M>>,
        l: usize,
        r: usize,
        from: usize,
        to: usize,
    ) -> MapAgg<M> {
        if x.id as usize <= self.len {
            let start = x.id as usize + (from - l);
            return M::act_agg(&self.initial.product(start, start + (to - from)), &x.act)
                .expect("partial action");
        }
        if l == from && r == to {
            return self.value(x, from, to);
        }
        let node = &self.nodes[!x.id as usize];
        let m = l + node.mid;
        let [a, b] = &node.children;
        let val = if to <= m {
            self.query(a, l, m, from, to)
        } else if m <= from {
            self.query(b, m, r, from, to)
        } else {
            M::agg_operate(&self.query(a, l, m, from, m), &self.query(b, m, r, m, to))
        };
        M::act_agg(&val, &x.act).expect("partial action")
    }

    fn partition<const REV: bool, P>(
        &self,
        x: Edge<LazyMapAct<M>>,
        range: Range<usize>,
        bound: usize,
        acc: &mut MapAgg<M>,
        pred: &mut P,
    ) -> Option<usize>
    where
        P: FnMut(&MapAgg<M>) -> bool,
    {
        let (l, r) = (range.start, range.end);
        let (outside, inside) = if REV {
            (bound <= l, r <= bound)
        } else {
            (r <= bound, bound <= l)
        };
        if range.is_empty() || outside {
            return None;
        }
        if inside {
            let value = self.value(&x, l, r);
            let next = if REV {
                M::agg_operate(&value, acc)
            } else {
                M::agg_operate(acc, &value)
            };
            if pred(&next) {
                *acc = next;
                return None;
            }
            if r - l == 1 {
                return Some(if REV { r } else { l });
            }
        }
        let (a, m, b) = self.children(x, l, r);
        let mut parts = [(a, l..m), (b, m..r)];
        if REV {
            parts.reverse();
        }
        parts
            .into_iter()
            .find_map(|(child, range)| self.partition::<REV, _>(child, range, bound, acc, pred))
    }
}

pub trait InitialProduct<T> {
    fn product(&self, l: usize, r: usize) -> T;
}
impl<T, F> InitialProduct<T> for F
where
    F: Fn(usize, usize) -> T,
{
    fn product(&self, l: usize, r: usize) -> T {
        self(l, r)
    }
}
impl<M> InitialProduct<M::T> for StaticRangeProduct<M>
where
    M: Monoid,
{
    fn product(&self, l: usize, r: usize) -> M::T {
        self.fold(l, r)
    }
}
impl<M> InitialProduct<M::T> for Accumulate<M>
where
    M: Group,
{
    fn product(&self, l: usize, r: usize) -> M::T {
        self.fold(l..r)
    }
}

const ALIGN_HEIGHT: u8 = 4;
const MIDPOINT: u8 = 1 << 7;

// Initial slices store their start index. Allocated nodes count down from u32::MAX.
#[derive(Clone)]
struct Edge<A> {
    id: u32,
    act: A,
}

struct Node<V, A> {
    children: [Edge<A>; 2],
    mid: usize,
    value: V,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        algebra::{
            ConcatenateOperation, RangeProductRangeUpdate, RangeSumRangeAdd, RangeSumRangeLinear,
        },
        tools::{WithEmptySegment, Xorshift},
    };

    #[test]
    fn test_branching_update_and_copy() {
        let mut rng = Xorshift::default();
        for n in [0, 1, 2, 3, 7, 16, 31, 64, 129, 257] {
            let blank = PersistentLazySegmentTree::<
                RangeProductRangeUpdate<ConcatenateOperation<u8>>,
            >::new(n);
            assert_eq!(blank.base().len(), n);
            assert_eq!(blank.fold_all(blank.base()), (vec![], 0));
            let a: Vec<_> = (0..n).map(|i| i as u8).collect();
            let mut seg = PersistentLazySegmentTree::<
                RangeProductRangeUpdate<ConcatenateOperation<u8>>,
            >::from_keys(a.iter().map(|&x| vec![x]));
            assert_eq!(seg.base().len(), n);
            assert_eq!(seg.base().is_empty(), n == 0);
            let mut versions = vec![(seg.base(), a.clone())];
            for i in 0..12288 {
                let k = if i % 8 == 7 {
                    rng.random(0..versions.len())
                } else {
                    i
                };
                let (v, mut current) = versions[k].clone();
                let (l, r) = rng.random(WithEmptySegment(n));
                let range = if i % 61 == 0 { 0..n } else { l..r };
                let v = if i % 5 == 0 {
                    let (src, other) = &versions[rng.random(0..versions.len())];
                    current[range.clone()].copy_from_slice(&other[range.clone()]);
                    seg.copy_range(v, *src, range)
                } else if i % 5 == 1 && l < r {
                    current[l] = rng.random(0..=u8::MAX);
                    seg.set(v, l, (vec![current[l]], 1))
                } else {
                    let x = rng.random(0..=u8::MAX);
                    current[range.clone()].fill(x);
                    seg.update(v, range, Some(vec![x]))
                };
                assert_eq!(seg.fold_all(v).0, current);
                versions.push((v, current));
                let (v, other) = &versions[rng.random(0..versions.len())];
                let (l, r) = rng.random(WithEmptySegment(n));
                assert_eq!(seg.fold(*v, l..r).0, other[l..r]);
                if i % 4 == 0 {
                    let len = r - l;
                    assert_eq!(
                        seg.partition_point_acc(*v, l, |x| x.1 <= len),
                        (r, (other[l..r].to_vec(), len))
                    );
                    assert_eq!(
                        seg.rpartition_point_acc(*v, r, |x| x.1 <= len),
                        (l, (other[l..r].to_vec(), len))
                    );
                }
                if n != 0 {
                    let j = rng.random(0..n);
                    assert_eq!(seg.get(*v, j).0, [other[j]]);
                }
            }
            for (node, &rank) in seg.nodes.iter().zip(&seg.ranks) {
                if node.mid == 0 {
                    assert_eq!(rank, 0);
                } else if rank == MIDPOINT {
                    for edge in &node.children {
                        assert!(matches!(seg.rank(edge), 0..=ALIGN_HEIGHT | MIDPOINT));
                    }
                } else {
                    let [a, b] = node.children.each_ref().map(|edge| seg.rank(edge));
                    assert_eq!(rank & MIDPOINT, (a | b) & MIDPOINT);
                    let (a, b) = (a & !MIDPOINT, b & !MIDPOINT);
                    assert!(a.abs_diff(b) <= 1);
                    assert_eq!(rank & !MIDPOINT, a.max(b) + 1);
                }
            }
        }
    }

    #[test]
    fn test_split_and_concat() {
        let mut rng = Xorshift::default();
        for n in [0, 1, 2, 3, 7, 16, 31, 64, 129, 257] {
            let mut a: Vec<_> = (0..n).map(|i| i as u8).collect();
            let mut tree = PersistentLazySegmentTree::<
                RangeProductRangeUpdate<ConcatenateOperation<u8>>,
            >::from_keys(a.iter().map(|&x| vec![x]));
            let mut v = tree.base();
            for step in 0..2048 {
                let i = match step % 5 {
                    0 => 0,
                    1 => n,
                    2 => n.min(1),
                    _ => rng.random(0..=n),
                };
                let (l, r) = tree.split_at(v, i);
                assert_eq!(tree.fold_all(l).0, a[..i]);
                assert_eq!(tree.fold_all(r).0, a[i..]);
                let rotated = tree.concat(r, l);
                assert_eq!(tree.fold_all(v).0, a);
                a.rotate_left(i);
                let (start, end) = rng.random(WithEmptySegment(n));
                let x = rng.random(..);
                v = tree.update(rotated, start..end, Some(vec![x]));
                a[start..end].fill(x);
                assert_eq!(tree.fold_all(v).0, a);
                assert_eq!(tree.fold(v, start..end).0, a[start..end]);
                assert_eq!(tree.partition_point_acc(v, 0, |x| x.1 <= i).0, i);
                assert_eq!(tree.rpartition_point_acc(v, n, |x| x.1 <= n - i).0, i);
            }
        }
    }

    #[test]
    fn test_doubling() {
        let mut tree =
            PersistentLazySegmentTree::<RangeSumRangeAdd<i128>>::with_initial(3, |l, r| {
                ((l + 1..=r).sum::<usize>() as i128, (r - l) as i128)
            });
        let mut v = tree.base();
        for k in 0..usize::BITS - 1 {
            assert_eq!(v.len(), 3 << k);
            assert_eq!(tree.fold_all(v), (6 << k, 3 << k));
            let end = v.len() - 1;
            let u = tree.update(v, end - 1.., 7);
            assert_eq!(tree.get(u, end), (10, 1));
            let (l, r) = tree.split_at(u, end);
            let w = tree.concat(r, l);
            assert_eq!(tree.fold(w, 0..2), (11, 2));
            assert_eq!(tree.fold_all(w), ((6 << k) + 14, 3 << k));
            assert_eq!(tree.get(v, end), (3, 1));
            if k < usize::BITS - 2 {
                v = tree.concat(v, v);
            }
        }
    }

    #[test]
    fn test_aligned_copies() {
        let mut rng = Xorshift::default();
        for n in [1, 2, 3, 7, 16, 31, 64, 129, 257, 513] {
            let a: Vec<_> = (0..n as i64).collect();
            let mut tree = PersistentLazySegmentTree::<RangeSumRangeLinear<i64>>::from_group_keys(
                a.iter().copied(),
            );
            let doubled = tree.concat(tree.base(), tree.base());
            let mut versions = vec![(tree.base(), a)];
            for i in 0..4096 {
                let (v, mut a) = versions[i].clone();
                let (l, r) = if i < 64 {
                    let k = (i / 2 + i % 2 * (n / 2)) % n;
                    (k, k + 1)
                } else {
                    rng.random(WithEmptySegment(n))
                };
                let (src, b) = &versions[rng.random(0..=i)];
                let next = if i >= 64 && i % 2 == 0 {
                    a[l..r].copy_from_slice(&b[l..r]);
                    tree.copy_range(v, *src, l..r)
                } else {
                    let m = rng.random(-1..=1);
                    let c = rng.random(1..=50);
                    for x in &mut a[l..r] {
                        *x = m * *x + c;
                    }
                    tree.update(v, l..r, (m, c))
                };
                assert_eq!(
                    tree.fold(*src, l..r),
                    (b[l..r].iter().sum(), (r - l) as i64)
                );
                assert_eq!(tree.fold_all(next), (a.iter().sum(), n as i64));
                if i >= 64 && i % 257 == 1 {
                    let mixed = tree.copy_range(next, doubled, ..);
                    assert_eq!(tree.fold_all(mixed), tree.fold_all(tree.base()));
                    let (left, right) = tree.split_at(next, l);
                    let rotated = tree.concat(right, left);
                    let mixed = tree.copy_range(rotated, left, ..);
                    let mut expected = a.clone();
                    expected.rotate_left(l);
                    expected[..l].copy_from_slice(&a[..l]);
                    let mixed = tree.update(mixed, l..r, (-1, 2));
                    for x in &mut expected[l..r] {
                        *x = 2 - *x;
                    }
                    assert_eq!(tree.fold_all(mixed), (expected.iter().sum(), n as i64));
                    assert_eq!(tree.fold(mixed, l..r).0, expected[l..r].iter().sum::<i64>());
                }
                versions.push((next, a));
            }
        }
    }
}
