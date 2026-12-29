use super::{LazyMapAct, LazyMapMonoid, MapAgg, RangeBoundsExt};
use std::{
    fmt::{self, Debug, Formatter},
    ops::{Range, RangeBounds},
};

/// Sparse range actions. Only update boundaries allocate branches, at most two per update.
/// Prefer LazySegmentTree when an array of all coordinates fits and initialization is affordable.
pub struct LazySegmentTreeMap<M, F = fn(usize, usize) -> MapAgg<M>>
where
    M: LazyMapMonoid,
{
    root: Option<Box<Root<M, F>>>,
}

impl<M, F> Clone for LazySegmentTreeMap<M, F>
where
    M: LazyMapMonoid,
    F: Clone,
{
    fn clone(&self) -> Self {
        Self {
            root: self.root.as_ref().map(|root| {
                Box::new(Root {
                    piece: root.piece.clone(),
                    initial: root.initial.clone(),
                    n: root.n,
                })
            }),
        }
    }
}

impl<M, F> Debug for LazySegmentTreeMap<M, F>
where
    M: LazyMapMonoid,
    MapAgg<M>: Debug,
    LazyMapAct<M>: Debug,
{
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.debug_struct("LazySegmentTreeMap")
            .field("n", &self.root.as_ref().map_or(0, |root| root.n))
            .field("root", &self.root.as_ref().map(|root| &root.piece))
            .finish()
    }
}

impl<M> LazySegmentTreeMap<M>
where
    M: LazyMapMonoid,
{
    /// Uses the aggregate identity for every untouched interval.
    pub fn new(n: usize) -> Self {
        Self::with_initial(n, (|_, _| M::agg_unit()) as fn(usize, usize) -> MapAgg<M>)
    }

    /// `initial(l, r)` must return the product of the initial keys in [l, r).
    /// If `act_agg` can return `None` (e.g. `RangeSumRangeChmin`), each update
    /// or partial fold can revisit every key in an unsplit interval through
    /// `initial`. Use `LazySegmentTree` for such actions.
    pub fn with_initial<F>(n: usize, initial: F) -> LazySegmentTreeMap<M, F>
    where
        F: Fn(usize, usize) -> MapAgg<M>,
    {
        LazySegmentTreeMap {
            root: (n != 0).then(|| {
                Box::new(Root {
                    piece: Piece {
                        value: initial(0, n),
                        act: M::act_unit(),
                        height: 0,
                        body: None,
                    },
                    n,
                    initial,
                })
            }),
        }
    }
}

impl<M, F> LazySegmentTreeMap<M, F>
where
    M: LazyMapMonoid,
    F: Fn(usize, usize) -> MapAgg<M>,
{
    pub fn update<R>(&mut self, range: R, x: LazyMapAct<M>)
    where
        R: RangeBounds<usize>,
    {
        let range = range
            .to_range_bounded(0, self.len())
            .expect("invalid range");
        if range.is_empty() || M::is_act_unit(&x) {
            return;
        }
        let root = self.root.as_mut().unwrap();
        Self::change(
            &root.initial,
            &mut root.piece,
            0,
            root.n,
            &range,
            &mut |initial, p, l, r| Self::apply(initial, p, l, r, &x),
        );
    }
    pub fn fold<R>(&mut self, range: R) -> MapAgg<M>
    where
        R: RangeBounds<usize>,
    {
        let range = range
            .to_range_bounded(0, self.len())
            .expect("invalid range");
        if range.is_empty() {
            return M::agg_unit();
        }
        let root = self.root.as_mut().unwrap();
        Self::query(
            &root.initial,
            &mut root.piece,
            0,
            root.n,
            range.start,
            range.end,
        )
    }
    pub fn set(&mut self, k: usize, x: MapAgg<M>) {
        let root = self.root.as_mut().unwrap();
        assert!(k < root.n);
        let mut value = Some(x);
        Self::change(
            &root.initial,
            &mut root.piece,
            0,
            root.n,
            &(k..k + 1),
            &mut |_, p, _, _| {
                p.value = value.take().unwrap();
                p.act = M::act_unit();
            },
        );
    }
    pub fn get(&mut self, k: usize) -> MapAgg<M> {
        self.fold(k..=k)
    }
    pub fn fold_all(&self) -> MapAgg<M> {
        self.root
            .as_ref()
            .map_or_else(M::agg_unit, |root| root.piece.value.clone())
    }
    pub fn partition_point_acc<P>(&mut self, left: usize, mut pred: P) -> usize
    where
        P: FnMut(&MapAgg<M>) -> bool,
    {
        let Some(Root { piece, initial, n }) = self.root.as_deref_mut() else {
            return 0;
        };
        let mut acc = M::agg_unit();
        Self::search::<false, _>(initial, piece, 0, *n, left, &mut |v| {
            let next = M::agg_operate(&acc, v);
            if !pred(&next) {
                return false;
            }
            acc = next;
            true
        })
        .unwrap_or(*n)
    }
    pub fn rpartition_point_acc<P>(&mut self, right: usize, mut pred: P) -> usize
    where
        P: FnMut(&MapAgg<M>) -> bool,
    {
        let Some(Root { piece, initial, n }) = self.root.as_deref_mut() else {
            return 0;
        };
        let mut acc = M::agg_unit();
        Self::search::<true, _>(initial, piece, 0, *n, right, &mut |v| {
            let next = M::agg_operate(v, &acc);
            if !pred(&next) {
                return false;
            }
            acc = next;
            true
        })
        .unwrap_or(0)
    }

    fn len(&self) -> usize {
        self.root.as_ref().map_or(0, |root| root.n)
    }

    fn mapped(initial: &F, l: usize, r: usize, act: &LazyMapAct<M>) -> MapAgg<M> {
        let value = initial(l, r);
        if M::is_act_unit(act) {
            return value;
        }
        if let Some(value) = M::act_agg(&value, act) {
            return value;
        }
        assert!(r - l > 1, "act failed on leaf");
        let m = l.midpoint(r);
        M::agg_operate(
            &Self::mapped(initial, l, m, act),
            &Self::mapped(initial, m, r, act),
        )
    }

    fn product(values: &[MapAgg<M>]) -> MapAgg<M> {
        let mut acc = M::agg_unit();
        for x in values {
            M::agg_operate_assign(&mut acc, x);
        }
        acc
    }

    fn flush(values: &mut [MapAgg<M>], act: &mut LazyMapAct<M>) {
        if !M::is_act_unit(act) {
            for x in values {
                *x = M::act_agg(x, act).expect("act failed on leaf");
            }
            *act = M::act_unit();
        }
    }

    fn apply(
        initial: &F,
        p: &mut Piece<MapAgg<M>, LazyMapAct<M>>,
        l: usize,
        r: usize,
        act: &LazyMapAct<M>,
    ) {
        if let Some(value) = M::act_agg(&p.value, act) {
            p.value = value;
            M::act_operate_assign(&mut p.act, act);
        } else if let Some(Body::Split(b)) = p.body.as_deref_mut() {
            let composed = M::act_operate(&p.act, act);
            p.act = M::act_unit();
            Self::apply(initial, &mut b.children[0], l, b.mid, &composed);
            Self::apply(initial, &mut b.children[1], b.mid, r, &composed);
            Self::pull(p);
        } else if let Some(Body::Values(values)) = p.body.as_deref_mut() {
            M::act_operate_assign(&mut p.act, act);
            Self::flush(values, &mut p.act);
            p.value = Self::product(values);
        } else {
            assert!(r - l > 1, "act failed on leaf");
            M::act_operate_assign(&mut p.act, act);
            p.value = Self::mapped(initial, l, r, &p.act);
        }
    }

    fn push(initial: &F, p: &mut Piece<MapAgg<M>, LazyMapAct<M>>, l: usize, r: usize) {
        if !M::is_act_unit(&p.act) {
            let b = Body::branch(&mut p.body);
            Self::apply(initial, &mut b.children[0], l, b.mid, &p.act);
            Self::apply(initial, &mut b.children[1], b.mid, r, &p.act);
            p.act = M::act_unit();
        }
    }

    fn pull(p: &mut Piece<MapAgg<M>, LazyMapAct<M>>) {
        let b = Body::branch(&mut p.body);
        let [a, c] = &b.children;
        p.value = M::agg_operate(&a.value, &c.value);
        p.height = 1 + a.height.max(c.height);
    }

    fn balance(p: &mut Piece<MapAgg<M>, LazyMapAct<M>>) {
        let b = Body::branch(&mut p.body);
        let [left, right] = &b.children;
        let (hl, hr) = (left.height, right.height);
        p.value = M::agg_operate(&left.value, &right.value);
        p.height = 1 + hl.max(hr);
        if hl.abs_diff(hr) <= 1 {
            return;
        }
        let side = usize::from(hr > hl);
        let heavy = &mut b.children[side];
        let children = &Body::branch(&mut heavy.body).children;
        if children[1 - side].height > children[side].height {
            Self::rotate(heavy, 1 - side);
        }
        Self::rotate(p, side);
    }

    fn rotate(p: &mut Piece<MapAgg<M>, LazyMapAct<M>>, side: usize) {
        let b = Body::branch(&mut p.body);
        let [first, last] = &mut b.children;
        // The child that grew was visited by this edit and has no pending action.
        let (heavy, light) = if side == 0 {
            (first, last)
        } else {
            (last, first)
        };
        let h = Body::branch(&mut heavy.body);
        std::mem::swap(&mut b.mid, &mut h.mid);
        std::mem::swap(light, &mut h.children[side]);
        h.children.swap(0, 1);
        Self::pull(heavy);
        b.children.swap(0, 1);
        Self::pull(p);
    }

    fn change<G>(
        initial: &F,
        p: &mut Piece<MapAgg<M>, LazyMapAct<M>>,
        l: usize,
        r: usize,
        range: &Range<usize>,
        edit: &mut G,
    ) where
        G: FnMut(&F, &mut Piece<MapAgg<M>, LazyMapAct<M>>, usize, usize),
    {
        if range.start <= l && r <= range.end {
            edit(initial, p, l, r);
            return;
        }
        // The block replaces all future branches inside this short interval.
        if p.body.is_none() && r - l <= 64 {
            p.body = Some(Box::new(Body::Values(
                (l..r).map(|i| initial(i, i + 1)).collect(),
            )));
        }
        if let Some(Body::Values(values)) = p.body.as_deref_mut() {
            Self::flush(values, &mut p.act);
            for k in range.start.max(l)..range.end.min(r) {
                let mut leaf = Piece {
                    value: values[k - l].clone(),
                    act: M::act_unit(),
                    height: 0,
                    body: None,
                };
                edit(initial, &mut leaf, k, k + 1);
                values[k - l] = leaf.value;
            }
            p.value = Self::product(values);
            return;
        }
        if p.body.is_none() {
            let at = if l < range.start {
                range.start
            } else {
                range.end
            };
            let leaf = |l, r| Piece {
                value: Self::mapped(initial, l, r, &p.act),
                act: p.act.clone(),
                height: 0,
                body: None,
            };
            p.body = Some(Box::new(Body::Split(Branch {
                mid: at,
                children: [leaf(l, at), leaf(at, r)],
            })));
            p.act = M::act_unit();
        } else {
            Self::push(initial, p, l, r);
        }
        let b = Body::branch(&mut p.body);
        if range.start < b.mid {
            Self::change(initial, &mut b.children[0], l, b.mid, range, edit);
        }
        if b.mid < range.end {
            Self::change(initial, &mut b.children[1], b.mid, r, range, edit);
        }
        Self::balance(p);
    }

    fn query(
        initial: &F,
        p: &mut Piece<MapAgg<M>, LazyMapAct<M>>,
        l: usize,
        r: usize,
        from: usize,
        to: usize,
    ) -> MapAgg<M> {
        if l == from && r == to {
            return p.value.clone();
        }
        if let Some(Body::Values(values)) = p.body.as_deref_mut() {
            Self::flush(values, &mut p.act);
            return Self::product(&values[from - l..to - l]);
        }
        if p.body.is_none() {
            return Self::mapped(initial, from, to, &p.act);
        }
        Self::push(initial, p, l, r);
        let b = Body::branch(&mut p.body);
        if to <= b.mid {
            Self::query(initial, &mut b.children[0], l, b.mid, from, to)
        } else if b.mid <= from {
            Self::query(initial, &mut b.children[1], b.mid, r, from, to)
        } else {
            M::agg_operate(
                &Self::query(initial, &mut b.children[0], l, b.mid, from, b.mid),
                &Self::query(initial, &mut b.children[1], b.mid, r, b.mid, to),
            )
        }
    }

    fn search<const REV: bool, P>(
        initial: &F,
        p: &mut Piece<MapAgg<M>, LazyMapAct<M>>,
        mut l: usize,
        mut r: usize,
        bound: usize,
        accept: &mut P,
    ) -> Option<usize>
    where
        P: FnMut(&MapAgg<M>) -> bool,
    {
        if if REV { bound <= l } else { r <= bound } {
            return None;
        }
        if if REV { r <= bound } else { bound <= l } {
            if accept(&p.value) {
                return None;
            }
            if r - l == 1 {
                return Some(if REV { r } else { l });
            }
        }
        if let Some(Body::Values(values)) = p.body.as_deref_mut() {
            Self::flush(values, &mut p.act);
            return if REV {
                (l..r.min(bound))
                    .rev()
                    .find(|&k| !accept(&values[k - l]))
                    .map(|k| k + 1)
            } else {
                (l.max(bound)..r).find(|&k| !accept(&values[k - l]))
            };
        }
        if p.body.is_none() {
            let end = if REV { l } else { r };
            if REV {
                r = r.min(bound);
            } else {
                l = l.max(bound);
            }
            while l < r {
                let m = l.midpoint(r);
                let (a, c) = if REV { (m, r) } else { (l, m + 1) };
                let ok = accept(&Self::mapped(initial, a, c, &p.act));
                if REV {
                    if ok {
                        r = m;
                    } else {
                        l = m + 1;
                    }
                } else if ok {
                    l = m + 1;
                } else {
                    r = m;
                }
            }
            return (l != end).then_some(l);
        }
        Self::push(initial, p, l, r);
        let b = Body::branch(&mut p.body);
        let [left, right] = &mut b.children;
        let mut parts = [(left, l, b.mid), (right, b.mid, r)];
        if REV {
            parts.reverse();
        }
        parts
            .into_iter()
            .find_map(|(child, a, c)| Self::search::<REV, _>(initial, child, a, c, bound, accept))
    }
}

struct Root<M, F>
where
    M: LazyMapMonoid,
{
    piece: Piece<MapAgg<M>, LazyMapAct<M>>,
    initial: F,
    n: usize,
}

#[derive(Debug, Clone)]
struct Piece<V, A> {
    value: V,
    act: A,
    height: u8,
    body: Option<Box<Body<V, A>>>,
}

#[derive(Debug, Clone)]
enum Body<V, A> {
    Values(Box<[V]>),
    Split(Branch<V, A>),
}

impl<V, A> Body<V, A> {
    fn branch(body: &mut Option<Box<Self>>) -> &mut Branch<V, A> {
        let Some(Self::Split(b)) = body.as_deref_mut() else {
            unreachable!()
        };
        b
    }
}

#[derive(Debug, Clone)]
struct Branch<V, A> {
    mid: usize,
    children: [Piece<V, A>; 2],
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        algebra::{RangeMaxRangeUpdate, RangeSumRangeAdd, RangeSumRangeLinear},
        rand,
        tools::{
            NotEmptySegment, WithEmptySegment, Xorshift,
            testutil::{ConcatUpdate, DescendAffine, sequence_cases},
        },
    };

    const N: usize = 1_000;
    const Q: usize = 20_000;
    const A: i64 = 1_000_000_000;

    fn branches<V, A>(p: &Piece<V, A>) -> usize {
        if let Some(Body::Split(b)) = p.body.as_deref() {
            let [a, c] = &b.children;
            assert!(a.height.abs_diff(c.height) <= 1);
            assert_eq!(p.height, 1 + a.height.max(c.height));
            1 + branches(a) + branches(c)
        } else {
            usize::from(matches!(p.body.as_deref(), Some(Body::Values(_))))
        }
    }

    #[test]
    fn test_lazy_segment_tree_map() {
        let mut rng = Xorshift::default();
        // Range Sum Query & Range Add Query
        let mut arr = vec![0i64; N];
        let mut seg = LazySegmentTreeMap::<RangeSumRangeAdd<_>>::new(N);
        for i in 0..N {
            seg.set(i, (0i64, 1i64));
        }
        for _ in 0..Q {
            rand!(rng, (l, r): NotEmptySegment(N));
            match rng.rand(3) {
                0 => {
                    // Range Add Query
                    rand!(rng, x: -A..A);
                    seg.update(l..r, x);
                    for a in arr[l..r].iter_mut() {
                        *a += x;
                    }
                }
                1 => {
                    // Point Set Query
                    rand!(rng, k: 0..N, x: -A..A);
                    seg.set(k, (x, 1));
                    arr[k] = x;
                }
                _ => {
                    // Range Sum Query
                    let res = arr[l..r].iter().sum();
                    assert_eq!(seg.fold(l..r).0, res);
                }
            }
            rand!(rng, k: 0..N);
            assert_eq!(seg.get(k).0, arr[k]);
            assert_eq!(seg.fold_all().0, arr.iter().sum());
        }

        // Range Max Query & Range Update Query & Binary Search Query
        let mut arr = vec![i64::MIN; N];
        let mut seg = LazySegmentTreeMap::<RangeMaxRangeUpdate<_>>::new(N);
        for _ in 0..Q {
            rand!(rng, ty: 0..5, (l, r): NotEmptySegment(N));
            match ty {
                0 => {
                    // Range Update Query
                    rand!(rng, x: -A..A);
                    seg.update(l..r, Some(x));
                    arr[l..r].iter_mut().for_each(|a| *a = x);
                }
                1 => {
                    // Range Max Query
                    let res = arr[l..r].iter().max().cloned().unwrap_or_default();
                    assert_eq!(seg.fold(l..r), res);
                }
                2 => {
                    // Binary Search Query
                    rand!(rng, left: ..=N, x: -A..A);
                    assert_eq!(
                        seg.partition_point_acc(left, |&d| d < x),
                        arr[left..]
                            .iter()
                            .scan(i64::MIN, |acc, &a| {
                                *acc = a.max(*acc);
                                Some(*acc)
                            })
                            .position(|acc| acc >= x)
                            .map_or(N, |i| i + left),
                    );
                }
                3 => {
                    // Binary Search Query
                    rand!(rng, right: ..=N, x: -A..A);
                    assert_eq!(
                        seg.rpartition_point_acc(right, |&d| d < x),
                        arr[..right]
                            .iter()
                            .rev()
                            .scan(i64::MIN, |acc, &a| {
                                *acc = a.max(*acc);
                                Some(*acc)
                            })
                            .position(|acc| acc >= x)
                            .map_or(0, |i| right - i),
                    );
                }
                _ => {
                    // Point Set Query
                    rand!(rng, k: 0..N, x: -A..A);
                    seg.set(k, x);
                    arr[k] = x;
                }
            }
            rand!(rng, k: 0..N);
            assert_eq!(seg.get(k), arr[k]);
            assert_eq!(seg.fold_all(), *arr.iter().max().unwrap());
        }
    }

    #[test]
    fn test_lazy_segment_tree_map_concat() {
        let mut input_rng = Xorshift::default();
        let mut rng = Xorshift::default();
        for mut arr in sequence_cases(&mut input_rng, -A..=A, 0..=224) {
            let n = arr.len();
            let mut seg = LazySegmentTreeMap::<ConcatUpdate>::new(n);
            assert!(seg.fold_all().is_empty());
            assert_eq!(seg.partition_point_acc(0, |agg| agg.is_empty()), n);
            assert_eq!(seg.rpartition_point_acc(n, |agg| agg.is_empty()), 0);
            let gap = n / 3..2 * n / 3;
            let sparse_values: Vec<_> = arr
                .iter()
                .copied()
                .enumerate()
                .filter(|(i, _)| !gap.contains(i))
                .collect();
            for &(i, value) in &sparse_values {
                assert!(seg.get(i).is_empty());
                seg.set(i, vec![value]);
            }
            for (l, r) in (0..=n)
                .map(|i| (0, i))
                .chain((0..=n).map(|i| (i, n)))
                .chain(rng.random_iter(WithEmptySegment(n)).take(n))
            {
                let start = sparse_values.partition_point(|&(i, _)| i < l);
                let end = sparse_values.partition_point(|&(i, _)| i < r);
                let expected: Vec<_> = sparse_values[start..end]
                    .iter()
                    .map(|&(_, value)| value)
                    .collect();
                let next = sparse_values.get(end).map_or(n, |&(i, _)| i);
                let previous = sparse_values[..start].last().map_or(0, |&(i, _)| i + 1);
                assert_eq!(seg.fold(l..r), expected);
                assert_eq!(
                    seg.partition_point_acc(l, |agg| expected.starts_with(agg)),
                    next
                );
                assert_eq!(
                    seg.rpartition_point_acc(r, |agg| expected.ends_with(agg)),
                    previous
                );
            }
            for (i, &value) in arr.iter().enumerate().take(gap.end).skip(gap.start) {
                assert!(seg.get(i).is_empty());
                seg.set(i, vec![value]);
            }
            assert_eq!(seg.fold_all(), arr);
            for change in [false, true] {
                if change {
                    let first = rng.random(-A..A);
                    let second = rng.random(first + 1..=A);
                    seg.update(0..n, Some(first));
                    arr.fill(first);
                    seg.update(n / 2..n, Some(second));
                    arr[n / 2..].fill(second);
                    seg.update(n / 2..n / 2, Some(first - 1));
                    if n != 0 {
                        let index = rng.random(0..n);
                        seg.set(index, vec![second + 1]);
                        arr[index] = second + 1;
                    }
                    seg.update(0..n, None);
                }
                for (l, r) in (0..=n)
                    .map(|i| (0, i))
                    .chain((0..=n).map(|i| (i, n)))
                    .chain(rng.random_iter(WithEmptySegment(n)).take(n))
                {
                    let expected = &arr[l..r];
                    assert_eq!(seg.fold(l..r), expected);
                    assert_eq!(
                        seg.partition_point_acc(l, |agg| expected.starts_with(agg)),
                        r
                    );
                    assert_eq!(
                        seg.rpartition_point_acc(r, |agg| expected.ends_with(agg)),
                        l
                    );
                }
                for (i, &value) in arr.iter().enumerate() {
                    assert_eq!(seg.get(i), vec![value]);
                }
            }
        }
    }

    #[test]
    fn test_initial_products() {
        let mut rng = Xorshift::default();
        for n in [0, 1, 2, 3, 7, 16, 31, 64, 129, 257, 513] {
            let mut a: Vec<i64> = (0..n as i64).map(|i| i % 5).collect();
            let mut prefix = vec![0i64];
            for &x in &a {
                prefix.push(prefix.last().unwrap() + x);
            }
            let mut tree =
                LazySegmentTreeMap::<RangeSumRangeLinear<i64>>::with_initial(n, |l, r| {
                    (prefix[r] - prefix[l], (r - l) as i64)
                });
            let mut count = 0;
            for j in 0..=3 * n {
                let (l, r) = match j {
                    0 => (0, n),
                    1 => (n / 2, n),
                    _ if j < n => (j, j + 1),
                    _ => rng.random(WithEmptySegment(n)),
                };
                let mul = if j % 5 == 3 { 0 } else { 1 };
                let add = rng.random(1..=9);
                tree.update(l..r, (mul, add));
                for x in &mut a[l..r] {
                    *x = mul * *x + add;
                }
                let next = tree.root.as_ref().map_or(0, |root| branches(&root.piece));
                assert!(next <= count + 2);
                count = next;
                let (l, r) = rng.random(WithEmptySegment(n));
                assert_eq!(tree.fold(l..r), (a[l..r].iter().sum(), (r - l) as i64));
                assert_eq!(tree.fold_all(), (a.iter().sum(), n as i64));
                let limit = a[l..r].iter().sum::<i64>();
                assert_eq!(tree.partition_point_acc(l, |x| x.0 <= limit), r);
                assert_eq!(tree.rpartition_point_acc(r, |x| x.0 <= limit), l);
                assert_eq!(
                    tree.root.as_ref().map_or(0, |root| branches(&root.piece)),
                    count
                );
            }
        }
        let mut tree =
            LazySegmentTreeMap::<RangeSumRangeAdd<i128>>::with_initial(usize::MAX, |l, r| {
                (0, (r - l) as i128)
            });
        tree.update(.., 3);
        assert_eq!(
            tree.fold_all(),
            (3 * usize::MAX as i128, usize::MAX as i128)
        );
        tree.update(usize::MAX - 1.., 1);
        assert_eq!(tree.fold_all().0, 3 * usize::MAX as i128 + 1);
        assert_eq!(tree.get(usize::MAX - 1), (4, 1));
        assert_eq!(
            tree.rpartition_point_acc(usize::MAX, |x| x.0 <= 7),
            usize::MAX - 2
        );
        assert_eq!(tree.partition_point_acc(1, |x| x.0 <= 6), 3);
        assert_eq!(
            tree.root.as_ref().map_or(0, |root| branches(&root.piece)),
            1
        );
    }

    #[test]
    fn test_partial_initial_actions() {
        let mut rng = Xorshift::default();
        for n in [1, 2, 3, 4, 7, 8, 16, 32, 65, 128] {
            let mut a: Vec<_> = (0..n as i64).collect();
            let mut tree = LazySegmentTreeMap::<DescendAffine>::with_initial(n, |l, r| {
                (l as i64..r as i64).collect()
            });
            for step in 0..=n {
                let (l, r) = if step % 5 == 0 {
                    (0, n)
                } else {
                    rng.random(WithEmptySegment(n))
                };
                if step % 10 == 0 {
                    tree.update(.., (-1, 3));
                    for x in &mut a {
                        *x = 3 - *x;
                    }
                }
                let act = if step % 2 == 0 { (0, 1) } else { (-1, 2) };
                tree.update(l..r, act);
                for x in &mut a[l..r] {
                    *x = act.0 * *x + act.1;
                }
                for i in 0..=n {
                    assert_eq!(tree.fold(..i), a[..i]);
                    assert_eq!(tree.fold(i..), a[i..]);
                }
            }
        }
    }
}
