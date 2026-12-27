use super::{LazyMapAct, LazyMapMonoid, MapAgg, RangeBoundsExt, StaticRangeProduct};
use std::{
    fmt::{self, Debug, Formatter},
    ops::{Range, RangeBounds},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[must_use]
pub struct PersistentLazySegmentTreeVersion(usize);

/// Persistent range actions and copies between versions of the same sequence.
/// Use `PersistentSegmentTree` for point updates alone. Actions must be defined on every aggregate.
pub struct PersistentLazySegmentTree<M>
where
    M: LazyMapMonoid,
{
    len: usize,
    initial: StaticRangeProduct<M::AggMonoid>,
    roots: Vec<Edge<LazyMapAct<M>>>,
    nodes: Vec<Node<MapAgg<M>, LazyMapAct<M>>>,
}

impl<M> Debug for PersistentLazySegmentTree<M>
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
        const {
            assert!(
                M::PUSH.is_none(),
                "persistent updates require actions on every aggregate"
            )
        };
        let len = values.len();
        let initial = StaticRangeProduct::new(values);
        let base = Edge {
            id: 0,
            act: M::act_unit(),
        };
        Self {
            len,
            initial,
            roots: vec![base.clone()],
            nodes: vec![Node {
                children: [base.clone(), base],
                mid: 0,
                height: 0,
                value: M::agg_unit(),
            }],
        }
    }

    pub fn base(&self) -> PersistentLazySegmentTreeVersion {
        PersistentLazySegmentTreeVersion(0)
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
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
        let range = range.to_range_bounded(0, self.len).expect("invalid range");
        if range.is_empty() || M::is_act_unit(&act) {
            return version;
        }
        let root = self.apply(self.roots[version.0].clone(), 0, self.len, &range, &|x| {
            Self::mapped(x, &act)
        });
        self.save(root)
    }

    pub fn copy_range<R>(
        &mut self,
        dst: PersistentLazySegmentTreeVersion,
        src: PersistentLazySegmentTreeVersion,
        range: R,
    ) -> PersistentLazySegmentTreeVersion
    where
        R: RangeBounds<usize>,
    {
        let range = range.to_range_bounded(0, self.len).expect("invalid range");
        if range.is_empty() || dst == src {
            return dst;
        }
        let root = self.roots[src.0].clone();
        let root = self.slice(root, 0, self.len, range.start, range.end);
        self.replace(dst, range, root)
    }

    pub fn set(
        &mut self,
        version: PersistentLazySegmentTreeVersion,
        index: usize,
        value: MapAgg<M>,
    ) -> PersistentLazySegmentTreeVersion {
        assert!(index < self.len);
        let leaf = Edge {
            id: self.nodes.len() as u32,
            act: M::act_unit(),
        };
        self.nodes.push(Node {
            children: self.nodes[0].children.clone(),
            mid: 0,
            height: 0,
            value,
        });
        let root = self.apply(
            self.roots[version.0].clone(),
            0,
            self.len,
            &(index..index + 1),
            &|_| leaf.clone(),
        );
        self.save(root)
    }

    pub fn fold<R>(&self, version: PersistentLazySegmentTreeVersion, range: R) -> MapAgg<M>
    where
        R: RangeBounds<usize>,
    {
        let range = range.to_range_bounded(0, self.len).expect("invalid range");
        if range.is_empty() {
            return M::agg_unit();
        }
        self.query(&self.roots[version.0], 0, self.len, range.start, range.end)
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
            self.roots[version.0].clone(),
            0..self.len,
            left,
            &mut acc,
            &mut pred,
        );
        (pos.unwrap_or(self.len), acc)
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
            self.roots[version.0].clone(),
            0..self.len,
            right,
            &mut acc,
            &mut pred,
        );
        (pos.unwrap_or(0), acc)
    }

    fn save(&mut self, root: Edge<LazyMapAct<M>>) -> PersistentLazySegmentTreeVersion {
        let version = PersistentLazySegmentTreeVersion(self.roots.len());
        self.roots.push(root);
        version
    }

    fn replace(
        &mut self,
        version: PersistentLazySegmentTreeVersion,
        range: Range<usize>,
        mut root: Edge<LazyMapAct<M>>,
    ) -> PersistentLazySegmentTreeVersion {
        let old = self.roots[version.0].clone();
        if range.start > 0 {
            let prefix = self.slice(old.clone(), 0, self.len, 0, range.start);
            root = self.join(prefix, root, 0, range.start, range.end);
        }
        if range.end < self.len {
            let suffix = self.slice(old, 0, self.len, range.end, self.len);
            root = self.join(root, suffix, 0, range.end, self.len);
        }
        self.save(root)
    }

    #[inline]
    fn mapped(mut x: Edge<LazyMapAct<M>>, act: &LazyMapAct<M>) -> Edge<LazyMapAct<M>> {
        M::act_operate_assign(&mut x.act, act);
        x
    }

    #[inline]
    fn value(&self, x: &Edge<LazyMapAct<M>>, l: usize, r: usize) -> MapAgg<M> {
        if x.id == 0 {
            M::act_agg(&self.initial.fold(l, r), &x.act)
        } else {
            M::act_agg(&self.nodes[x.id as usize].value, &x.act)
        }
        .expect("partial action")
    }

    #[inline]
    fn split(&self, x: Edge<LazyMapAct<M>>) -> (Edge<LazyMapAct<M>>, usize, Edge<LazyMapAct<M>>) {
        let node = &self.nodes[x.id as usize];
        let [mut a, mut b] = node.children.clone();
        if !M::is_act_unit(&x.act) {
            a = Self::mapped(a, &x.act);
            b = Self::mapped(b, &x.act);
        }
        (a, node.mid as usize, b)
    }

    #[inline]
    fn height(&self, x: &Edge<LazyMapAct<M>>) -> u32 {
        self.nodes[x.id as usize].height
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
        let value = M::agg_operate(&self.value(&a, l, m), &self.value(&b, m, r));
        let height = self.height(&a).max(self.height(&b)) + 1;
        let id = self.nodes.len() as u32;
        self.nodes.push(Node {
            children: [a, b],
            mid: m as u32,
            height,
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
        let ha = self.height(&a);
        let hb = self.height(&b);
        if ha > hb + 1 {
            let (first, p, rest) = self.split(a);
            let tail = self.join(rest, b, p, m, r);
            if self.height(&tail) > self.height(&first) + 1 {
                let (x, q, last) = self.split(tail);
                if self.height(&x) > self.height(&last) {
                    let (u, t, v) = self.split(x);
                    let head = self.branch(first, u, l, p, t);
                    let tail = self.branch(v, last, t, q, r);
                    return self.branch(head, tail, l, t, r);
                }
                let head = self.branch(first, x, l, p, q);
                return self.branch(head, last, l, q, r);
            }
            self.branch(first, tail, l, p, r)
        } else if hb > ha + 1 {
            let (rest, p, last) = self.split(b);
            let head = self.join(a, rest, l, m, p);
            if self.height(&head) > self.height(&last) + 1 {
                let (first, q, x) = self.split(head);
                if self.height(&x) > self.height(&first) {
                    let (u, t, v) = self.split(x);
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

    fn apply<F>(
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
        if x.id == 0 {
            let mut y = act(x.clone());
            if l < range.start {
                y = self.branch(x.clone(), y, l, range.start, range.end.min(r));
            }
            if range.end < r {
                y = self.branch(y, x, l, range.end, r);
            }
            return y;
        }
        let (mut a, m, mut b) = self.split(x);
        if range.start < m {
            a = self.apply(a, l, m, range, act);
        }
        if m < range.end {
            b = self.apply(b, m, r, range, act);
        }
        self.join(a, b, l, m, r)
    }

    fn slice(
        &mut self,
        x: Edge<LazyMapAct<M>>,
        l: usize,
        r: usize,
        from: usize,
        to: usize,
    ) -> Edge<LazyMapAct<M>> {
        if x.id == 0 || (l == from && r == to) {
            return x;
        }
        let (a, m, b) = self.split(x);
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
        if x.id == 0 || (l == from && r == to) {
            return self.value(x, from, to);
        }
        let node = &self.nodes[x.id as usize];
        let m = node.mid as usize;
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
        let (a, m, b) = if x.id == 0 {
            (x.clone(), l.midpoint(r), x)
        } else {
            self.split(x)
        };
        let mut parts = [(a, l..m), (b, m..r)];
        if REV {
            parts.reverse();
        }
        parts
            .into_iter()
            .find_map(|(child, range)| self.partition::<REV, _>(child, range, bound, acc, pred))
    }
}

// A zero index denotes a whole interval of the initial sequence under one action.
#[derive(Clone)]
struct Edge<A> {
    id: u32,
    act: A,
}

struct Node<V, A> {
    children: [Edge<A>; 2],
    mid: u32,
    height: u32,
    value: V,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        algebra::{ConcatenateOperation, RangeProductRangeUpdate},
        tools::{WithEmptySegment, Xorshift},
    };

    #[test]
    fn test_branching_update_and_copy() {
        let mut rng = Xorshift::default();
        for n in [0, 1, 2, 3, 7, 16, 31, 64, 129, 257] {
            let blank = PersistentLazySegmentTree::<
                RangeProductRangeUpdate<ConcatenateOperation<u8>>,
            >::new(n);
            assert_eq!(blank.len(), n);
            assert_eq!(blank.fold_all(blank.base()), (vec![], 0));
            let a: Vec<_> = (0..n).map(|i| i as u8).collect();
            let mut seg = PersistentLazySegmentTree::<
                RangeProductRangeUpdate<ConcatenateOperation<u8>>,
            >::from_keys(a.iter().map(|&x| vec![x]));
            assert_eq!(seg.len(), n);
            assert_eq!(seg.is_empty(), n == 0);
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
            for node in &seg.nodes {
                if node.mid == 0 {
                    assert_eq!(node.height, 0);
                } else {
                    let [a, b] = node.children.each_ref().map(|edge| seg.height(edge));
                    assert!(a.abs_diff(b) <= 1);
                    assert_eq!(node.height, a.max(b) + 1);
                }
            }
        }
    }
}
