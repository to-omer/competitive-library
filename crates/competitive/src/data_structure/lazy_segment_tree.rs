use super::{LazyMapAct, LazyMapMonoid, MapAgg, RangeBoundsExt, prefetch_block};
use std::{
    fmt::{self, Debug, Formatter},
    mem::replace,
    ops::RangeBounds,
};

/// Range actions and folds. If an action cannot update an aggregate, the tree descends to its children.
pub struct LazySegmentTree<M>
where
    M: LazyMapMonoid,
{
    len: usize,
    n: usize,
    seg: Vec<MapAgg<M>>,
    lazy: Vec<LazyMapAct<M>>,
}

impl<M> Clone for LazySegmentTree<M>
where
    M: LazyMapMonoid,
{
    fn clone(&self) -> Self {
        Self {
            len: self.len,
            n: self.n,
            seg: self.seg.clone(),
            lazy: self.lazy.clone(),
        }
    }
}

impl<M> Debug for LazySegmentTree<M>
where
    M: LazyMapMonoid,
    MapAgg<M>: Debug,
    LazyMapAct<M>: Debug,
{
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.debug_struct("LazySegmentTree")
            .field("len", &self.len)
            .field("n", &self.n)
            .field("seg", &self.seg)
            .field("lazy", &self.lazy)
            .finish()
    }
}

impl<M> LazySegmentTree<M>
where
    M: LazyMapMonoid,
{
    /// Fills with the aggregate identity. Use `from_keys` for length-dependent aggregates.
    pub fn new(len: usize) -> Self {
        let n = len.next_power_of_two();
        Self::from_nodes(len, vec![M::agg_unit(); 2 * n])
    }
    pub fn from_vec(v: Vec<MapAgg<M>>) -> Self {
        Self::from_values(v.into_iter())
    }
    pub fn from_keys(keys: impl ExactSizeIterator<Item = M::Key>) -> Self {
        Self::from_values(keys.map(|key| M::single_agg(&key)))
    }
    #[inline]
    pub fn update<R>(&mut self, range: R, x: LazyMapAct<M>)
    where
        R: RangeBounds<usize>,
    {
        let range = range.to_range_bounded(0, self.len).expect("invalid range");
        if range.is_empty() || M::is_act_unit(&x) {
            return;
        }
        if range.len() == self.len {
            if self.n == self.len || M::PUSH.is_some() {
                self.update_at(1, &x);
            } else {
                // Ancestors crossing the padding never have a pending action.
                let mut k = (self.n + self.len) >> self.len.trailing_zeros();
                while k > 1 {
                    if k & 1 != 0 {
                        self.update_at(k - 1, &x);
                    }
                    k /= 2;
                    self.recalc_at(k);
                }
            }
            return;
        }
        // Combine updates with rebuilding each boundary path while its children are hot.
        let mut l = self.n + range.start;
        let mut r = self.n + range.end - 1;
        self.propagate_range(l, r);
        self.update_at(l, &x);
        if l != r {
            self.update_at(r, &x);
        }
        while l / 2 != r / 2 {
            if l & 1 == 0 {
                self.update_at(l + 1, &x);
            }
            if r & 1 == 1 {
                self.update_at(r - 1, &x);
            }
            l /= 2;
            r /= 2;
            self.recalc_at(l);
            self.recalc_at(r);
        }
        self.recalc(l);
    }
    #[inline]
    pub fn fold<R>(&mut self, range: R) -> MapAgg<M>
    where
        R: RangeBounds<usize>,
    {
        let range = range.to_range_bounded(0, self.len).expect("invalid range");
        if range.is_empty() {
            return M::agg_unit();
        }
        if range.len() == self.len {
            return self.fold_all();
        }
        if M::PUSH.is_none()
            && let Some(result) = (|| {
                let mut left_index = range.start + self.n - 1;
                let mut right_index = range.end + self.n;
                let mut left = M::agg_unit();
                let mut right = M::agg_unit();
                let mut has_left = false;
                let mut has_right = false;
                for _ in 0..(left_index ^ right_index).ilog2() {
                    if left_index & 1 == 0 {
                        left = M::agg_operate(&left, &self.seg[left_index ^ 1]);
                        has_left = true;
                    }
                    if right_index & 1 != 0 {
                        right = M::agg_operate(&self.seg[right_index ^ 1], &right);
                        has_right = true;
                    }
                    left_index >>= 1;
                    right_index >>= 1;
                    if has_left {
                        left = M::act_agg(&left, &self.lazy[left_index])?;
                    }
                    if has_right {
                        right = M::act_agg(&right, &self.lazy[right_index])?;
                    }
                }
                let mut result = M::agg_operate(&left, &right);
                while left_index > 1 {
                    left_index >>= 1;
                    result = M::act_agg(&result, &self.lazy[left_index])?;
                }
                Some(result)
            })()
        {
            return result;
        }
        let mut l = range.start + self.n;
        let mut r = range.end + self.n;
        self.propagate_range(l, r - 1);
        let mut vl = M::agg_unit();
        let mut vr = M::agg_unit();
        while l < r {
            if l & 1 != 0 {
                vl = M::agg_operate(&vl, &self.seg[l]);
                l += 1;
            }
            if r & 1 != 0 {
                r -= 1;
                vr = M::agg_operate(&self.seg[r], &vr);
            }
            l /= 2;
            r /= 2;
        }
        M::agg_operate(&vl, &vr)
    }
    pub fn set(&mut self, k: usize, x: MapAgg<M>) {
        assert!(k < self.len);
        let k = k + self.n;
        self.propagate(k);
        self.seg[k] = x;
        self.recalc(k);
    }
    pub fn get(&mut self, k: usize) -> MapAgg<M> {
        self.fold(k..k + 1)
    }
    pub fn fold_all(&self) -> MapAgg<M> {
        self.seg[1].clone()
    }
    pub fn partition_point_acc<P>(&mut self, left: usize, mut pred: P) -> usize
    where
        P: FnMut(&MapAgg<M>) -> bool,
    {
        let mut acc = M::agg_unit();
        if left == self.len {
            return self.len;
        }
        let mut k = left + self.n;
        self.propagate(k);
        loop {
            while k & 1 == 0 {
                k >>= 1;
            }
            let nacc = M::agg_operate(&acc, &self.seg[k]);
            if !pred(&nacc) {
                while k < self.n {
                    self.propagate_at(k);
                    k <<= 1;
                    let nacc = M::agg_operate(&acc, &self.seg[k]);
                    if pred(&nacc) {
                        acc = nacc;
                        k += 1;
                    }
                }
                return k - self.n;
            }
            acc = nacc;
            k += 1;
            if k.is_power_of_two() {
                return self.len;
            }
        }
    }
    pub fn rpartition_point_acc<P>(&mut self, right: usize, mut pred: P) -> usize
    where
        P: FnMut(&MapAgg<M>) -> bool,
    {
        let mut acc = M::agg_unit();
        if right == 0 {
            return 0;
        }
        let mut k = right + self.n;
        self.propagate(k - 1);
        loop {
            k -= 1;
            while k > 1 && k & 1 != 0 {
                k >>= 1;
            }
            let nacc = M::agg_operate(&self.seg[k], &acc);
            if !pred(&nacc) {
                while k < self.n {
                    self.propagate_at(k);
                    k = 2 * k + 1;
                    let nacc = M::agg_operate(&self.seg[k], &acc);
                    if pred(&nacc) {
                        acc = nacc;
                        k -= 1;
                    }
                }
                return k + 1 - self.n;
            }
            acc = nacc;
            if k.is_power_of_two() {
                return 0;
            }
        }
    }

    fn from_nodes(len: usize, seg: Vec<MapAgg<M>>) -> Self {
        let n = seg.len() / 2;
        let lazy = vec![M::act_unit(); if M::PUSH.is_some() { 0 } else { n }];
        Self { len, n, seg, lazy }
    }
    fn from_values(values: impl ExactSizeIterator<Item = MapAgg<M>>) -> Self {
        let len = values.len();
        let n = len.next_power_of_two();
        let mut seg = vec![M::agg_unit(); 2 * n];
        for (i, x) in values.enumerate() {
            seg[i + n] = x;
        }
        let mut tree = Self::from_nodes(len, seg);
        for i in (1..tree.n).rev() {
            tree.recalc_at(i);
        }
        tree
    }
    #[inline]
    fn update_at(&mut self, k: usize, x: &LazyMapAct<M>) {
        if M::PUSH.is_some() {
            if !M::try_act_agg(&mut self.seg[k], x) {
                self.propagate_at(k);
                self.update_at(2 * k, x);
                self.update_at(2 * k + 1, x);
                self.recalc_at(k);
            }
            return;
        }
        if M::is_act_unit(x) {
            return;
        }
        let applied = M::try_act_agg(&mut self.seg[k], x);
        if k < self.n {
            self.lazy[k] = M::act_operate(&self.lazy[k], x);
        }
        if applied {
            return;
        }
        if k < self.n {
            self.propagate_at(k);
            self.recalc_at(k);
        } else {
            panic!("act failed on leaf");
        }
    }
    #[inline]
    fn recalc_at(&mut self, k: usize) {
        self.seg[k] = M::agg_operate(&self.seg[2 * k], &self.seg[2 * k + 1]);
    }
    #[inline]
    fn propagate_at(&mut self, k: usize) {
        debug_assert!(k < self.n);
        if let Some(push) = M::PUSH {
            let (parents, children) = self.seg.split_at_mut(2 * k);
            push(&mut parents[k], children.first_chunk_mut().unwrap());
            return;
        }
        let x = replace(&mut self.lazy[k], M::act_unit());
        if M::is_act_unit(&x) {
            return;
        }
        self.update_at(2 * k, &x);
        self.update_at(2 * k + 1, &x);
    }
    #[inline]
    fn propagate(&mut self, k: usize) {
        for i in (1..=self.n.trailing_zeros()).rev() {
            self.propagate_at(k >> i);
        }
    }
    #[inline]
    fn recalc(&mut self, mut k: usize) {
        while k > 1 {
            k >>= 1;
            self.recalc_at(k);
        }
    }
    #[inline]
    fn prefetch(&self, l: usize, r: usize) {
        for d in 0..5 {
            for k in [l >> d, r >> d] {
                prefetch_block(&self.seg[k]);
                prefetch_block(&self.seg[k ^ 1]);
            }
        }
    }
    #[inline]
    fn propagate_range(&mut self, l: usize, r: usize) {
        if M::PUSH.is_some() {
            self.prefetch(l, r);
        }
        let common = usize::BITS - (l ^ r).leading_zeros();
        for h in (common.max(1)..=self.n.trailing_zeros()).rev() {
            self.propagate_at(l >> h);
        }
        for h in (1..common).rev() {
            self.propagate_at(l >> h);
            self.propagate_at(r >> h);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        algebra::{
            AdditiveOperation, ArrayOperation, Associative, Magma, MapMonoid, RangeChminChmaxAdd,
            RangeMaxRangeUpdate, RangeSumRangeAdd, RangeSumRangeChminChmaxAdd, Unital,
        },
        rand,
        tools::{
            NotEmptySegment, WithEmptySegment, Xorshift,
            testutil::{DescendAffine, sequence_cases},
        },
    };

    const N: usize = 1_000;
    const Q: usize = 20_000;
    const A: i64 = 1_000_000_000;

    crate::define_monoid!(
        HistoryAction,
        [i64; 4],
        |x, y| {
            let &[a, b, c, d] = x;
            let &[e, f, g, h] = y;
            [a * e, b * e + f, c + a * g, d + b * g + h]
        },
        [1, 0, 0, 0]
    );

    struct History;
    impl MapMonoid for History {
        type Key = i64;
        type AggMonoid = ArrayOperation<AdditiveOperation<i64>, 3>;
        fn single_agg(key: &Self::Key) -> MapAgg<Self> {
            [1, *key, 0]
        }
    }
    impl LazyMapMonoid for History {
        type ActMonoid = HistoryAction;

        fn act_agg(x: &MapAgg<Self>, act: &LazyMapAct<Self>) -> Option<MapAgg<Self>> {
            let &[n, current, history] = x;
            let &[a, b, c, d] = act;
            Some([n, a * current + b * n, history + c * current + d * n])
        }
    }

    struct SeparateAction;
    impl MapMonoid for SeparateAction {
        type Key = i64;
        type AggMonoid = RangeSumRangeChminChmaxAdd<i64>;
        fn single_agg(key: &i64) -> MapAgg<Self> {
            Self::AggMonoid::single_agg(key)
        }
    }
    impl LazyMapMonoid for SeparateAction {
        type ActMonoid = RangeChminChmaxAdd<i64>;
        fn act_agg(x: &MapAgg<Self>, a: &LazyMapAct<Self>) -> Option<MapAgg<Self>> {
            Self::AggMonoid::act_agg(x, a)
        }
    }

    #[test]
    fn test_aggregate_only_action() {
        let mut rng = Xorshift::default();
        let inputs: Vec<_> = sequence_cases(&mut rng, -5i64..=5, 0..=65).collect();
        for input in inputs {
            let n = input.len();
            let mut seg = LazySegmentTree::<History>::from_keys(input.iter().copied());
            let mut values: Vec<_> = input.into_iter().map(|x| (x, 0)).collect();
            for step in 0..64 {
                let a = rng.random(0..=n);
                let b = rng.random(0..=n);
                let (l, r) = if step < 2 {
                    (0, n)
                } else {
                    (a.min(b), a.max(b))
                };
                if step % 2 == 0 {
                    let value = rng.random(-5..=5);
                    seg.update(l..r, [0, value, 0, 0]);
                    for x in &mut values[l..r] {
                        x.0 = value;
                    }
                } else {
                    seg.update(l..r, [1, 0, 1, 0]);
                    for x in &mut values[l..r] {
                        x.1 += x.0;
                    }
                }
                let expected = [
                    (r - l) as i64,
                    values[l..r].iter().map(|x| x.0).sum(),
                    values[l..r].iter().map(|x| x.1).sum(),
                ];
                assert_eq!(seg.fold(l..r), expected);
                if n != 0 {
                    let i = rng.random(0..n);
                    assert_eq!(seg.get(i), [1, values[i].0, values[i].1]);
                }
            }
        }
    }

    #[test]
    fn test_lazy_segment_tree() {
        let mut rng = Xorshift::default();
        // Range Sum Query & Range Add Query
        rand!(rng, mut arr: [-A..A; N]);
        let mut seg =
            LazySegmentTree::<RangeSumRangeAdd<_>>::from_vec(arr.iter().map(|&a| (a, 1)).collect());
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
        rand!(rng, mut arr: [-A..A; N]);
        let mut seg = LazySegmentTree::<RangeMaxRangeUpdate<_>>::from_vec(arr.clone());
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
    fn test_range_clamps_and_add() {
        let mut rng = Xorshift::default();
        let inputs: Vec<_> =
            sequence_cases(&mut rng, -1_000_000i64..=1_000_000, 0..=1025).collect();
        for values in inputs {
            let n = values.len();
            let mut tree =
                LazySegmentTree::<RangeSumRangeChminChmaxAdd<_>>::from_keys(values.iter().copied());
            let mut separate = LazySegmentTree::<SeparateAction>::from_keys(values.iter().copied());
            // An absent element is the unit, which every action keeps.
            let mut values: Vec<_> = values.into_iter().map(Some).collect();
            for i in 0..768 {
                let (l, r) = rng.random(WithEmptySegment(n));
                let range = if i % 15 == 0 { 0..n } else { l..r };
                let mut x = rng.random(-1_000_000..=1_000_000);
                if i % 3 == 0 && n != 0 {
                    x = values[rng.random(0..n)].unwrap_or(x);
                }
                let mut act = match i % 8 {
                    0..=2 => {
                        for y in values[range.clone()].iter_mut().flatten() {
                            *y += x;
                        }
                        RangeChminChmaxAdd::add(x)
                    }
                    3 | 4 => {
                        for y in values[range.clone()].iter_mut().flatten() {
                            *y = (*y).min(x);
                        }
                        RangeChminChmaxAdd::chmin(x)
                    }
                    _ => {
                        for y in values[range.clone()].iter_mut().flatten() {
                            *y = (*y).max(x);
                        }
                        RangeChminChmaxAdd::chmax(x)
                    }
                };
                if i % 4 == 3 {
                    let add = rng.random(-1000..=1000);
                    act = RangeChminChmaxAdd::operate(&act, &RangeChminChmaxAdd::add(add));
                    for y in values[range.clone()].iter_mut().flatten() {
                        *y += add;
                    }
                }
                tree.update(range.clone(), act);
                separate.update(range, act);
                if n != 0 {
                    let j = rng.random(0..n);
                    if i % 32 == 0 {
                        tree.set(j, RangeSumRangeChminChmaxAdd::single(x, 1));
                        separate.set(j, RangeSumRangeChminChmaxAdd::single(x, 1));
                        values[j] = Some(x);
                    } else if i % 32 == 1 {
                        tree.set(j, RangeSumRangeChminChmaxAdd::unit());
                        separate.set(j, RangeSumRangeChminChmaxAdd::unit());
                        values[j] = None;
                    }
                }
                let (a, b) = rng.random(WithEmptySegment(n));
                let result = tree.fold(a..b);
                assert_eq!(result, separate.fold(a..b));
                assert_eq!(result.sum, values[a..b].iter().flatten().sum());
                assert_eq!(
                    result.min,
                    values[a..b]
                        .iter()
                        .flatten()
                        .copied()
                        .min()
                        .unwrap_or(i64::MAX)
                );
                assert_eq!(
                    result.max,
                    values[a..b]
                        .iter()
                        .flatten()
                        .copied()
                        .max()
                        .unwrap_or(i64::MIN)
                );
                assert_eq!(tree.fold_all().sum, values.iter().flatten().sum());
                if n != 0 {
                    let j = rng.random(0..n);
                    assert_eq!(tree.get(j).sum, values[j].unwrap_or(0));
                }
            }
        }
        for n in 1..=32 {
            let mut values: Vec<u64> = (0..n).collect();
            values[0] = u64::MAX - values.iter().sum::<u64>();
            let mut tree =
                LazySegmentTree::<RangeSumRangeChminChmaxAdd<_>>::from_keys(values.iter().copied());
            tree.update(.., RangeChminChmaxAdd::chmin(n));
            tree.update(.., RangeChminChmaxAdd::add(n));
            for x in &mut values {
                *x = (*x).min(n) + n;
            }
            assert_eq!(tree.get(0).sum, values[0]);
            for i in 0..=n {
                let add = rng.random(0..=n);
                let cap = rng.random(0..=2 * n);
                let floor = rng.random(0..=cap);
                let clamp = RangeChminChmaxAdd::operate(
                    &RangeChminChmaxAdd::chmin(cap),
                    &RangeChminChmaxAdd::chmax(floor),
                );
                let action = RangeChminChmaxAdd::operate(&RangeChminChmaxAdd::add(add), &clamp);
                tree.update(i as usize.., action);
                for x in &mut values[i as usize..] {
                    *x = (*x + add).clamp(floor, cap);
                }
                assert_eq!(tree.fold_all().sum, values.iter().sum());
            }
        }
    }

    #[test]
    fn test_noncommutative() {
        let mut rng = Xorshift::default();
        let inputs: Vec<_> = sequence_cases(&mut rng, -5i64..=5, 0..=65).collect();
        for mut values in inputs {
            let n = values.len();
            let mut seg = LazySegmentTree::<DescendAffine>::from_keys(values.iter().copied());
            for _ in 0..64 {
                let (l, r) = rng.random(WithEmptySegment(n));
                let act = (rng.random(-1..=1), rng.random(-5..=5));
                seg.update(l..r, act);
                for x in &mut values[l..r] {
                    *x = act.0 * *x + act.1;
                }
                let (l, r) = rng.random(WithEmptySegment(n));
                assert_eq!(seg.fold(l..r), values[l..r]);
                assert_eq!(seg.fold_all(), values);
                let len = r - l;
                assert_eq!(
                    seg.partition_point_acc(l, |x| x.len() <= len && values[l..].starts_with(x)),
                    r
                );
                assert_eq!(
                    seg.rpartition_point_acc(r, |x| x.len() <= len && values[..r].ends_with(x)),
                    l
                );
            }
        }
    }
}
