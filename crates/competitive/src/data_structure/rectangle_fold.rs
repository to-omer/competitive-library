use super::{
    AbelianGroup, AbelianMonoid, BinaryIndexedTree, Bounded, DiscreteSteps, RadixSortKey,
    RangeBoundsExt, SliceSortExt, prefetch_block,
};
use std::{
    fmt::{self, Debug},
    ops::Range,
};

/// Offline point additions and rectangle folds in query order. For online
/// queries use `WaveletMatrix` on a fixed sequence, or `CompressedSegmentTree2d`
/// on points known in advance. Folds over any subset of the additions, and
/// their inverses, must fit in the weight type.
/// A query sees only preceding additions and returns its index in the result of `execute`.
/// The number of points and twice the number of rectangles must each fit in `u32`.
pub struct PointAddRectangleFold<X, Y, M>(Events<X, Y, M::T>)
where
    M: AbelianGroup;

/// Offline additions over rectangles and point queries. The difference between
/// the folds over any two disjoint subsets of the additions must fit in the weight type.
/// A query sees only preceding additions and returns its index in the result of `execute`.
/// The number of points and twice the number of rectangles must each fit in `u32`.
pub struct RectangleAddPointGet<X, Y, M>(Events<X, Y, M::T>)
where
    M: AbelianGroup;

impl<X, Y, M> Clone for PointAddRectangleFold<X, Y, M>
where
    X: Clone,
    Y: Clone,
    M: AbelianGroup,
{
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<X, Y, M> Debug for PointAddRectangleFold<X, Y, M>
where
    M: AbelianGroup,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PointAddRectangleFold")
            .field("points", &self.0.points.len())
            .field("rectangles", &self.0.rectangles.len())
            .finish_non_exhaustive()
    }
}

impl<X, Y, M> Default for PointAddRectangleFold<X, Y, M>
where
    M: AbelianGroup,
{
    fn default() -> Self {
        Self::new()
    }
}

impl<X, Y, M> PointAddRectangleFold<X, Y, M>
where
    M: AbelianGroup,
{
    pub fn new() -> Self {
        Self::with_capacity(0, 0)
    }

    pub fn with_capacity(additions: usize, queries: usize) -> Self {
        Self(Events {
            points: Vec::with_capacity(additions),
            rectangles: Vec::with_capacity(queries),
            weights: Vec::with_capacity(additions),
            times: Vec::new(),
        })
    }
}

impl<X, Y, M> PointAddRectangleFold<X, Y, M>
where
    X: Bounded + Ord + Copy,
    Y: Bounded + Ord + Copy,
    M: AbelianGroup,
{
    pub fn add(&mut self, x: X, y: Y, weight: M::T) {
        self.0
            .times
            .resize(self.0.rectangles.len(), self.0.points.len());
        self.0.points.push((x, y));
        self.0.weights.push(weight);
    }

    pub fn query<R, S>(&mut self, x: R, y: S) -> usize
    where
        R: RangeBoundsExt<X>,
        S: RangeBoundsExt<Y>,
    {
        self.0.rectangles.push(rectangle(x, y));
        self.0.rectangles.len() - 1
    }

    pub fn execute(self) -> Vec<M::T>
    where
        X: RadixSortKey + DiscreteSteps<usize>,
        Y: RadixSortKey + DiscreteSteps<usize>,
    {
        let mut events = self.0;
        if events.rectangles.is_empty() {
            return Vec::new();
        }
        let n = events.times.first().copied().unwrap_or(events.points.len());
        // The dense sweep clones each weight into several block entries.
        if !direct(n, events.rectangles.len(), 8) && !std::mem::needs_drop::<M::T>() {
            let mut lo = events.points[0].0;
            let mut hi = lo;
            let mut bottom = events.points[0].1;
            let mut top = bottom;
            for &(x, y) in &events.points[..n] {
                lo = lo.min(x);
                hi = hi.max(x);
                bottom = bottom.min(y);
                top = top.max(y);
            }
            if let Some(span) = X::steps_between(&lo, &hi)
                && span < 4 * n
                && span < u32::MAX as usize
            {
                let ordered = span + 1 == n
                    && events.points[..n]
                        .iter()
                        .enumerate()
                        .all(|(i, p)| X::steps_between(&lo, &p.0) == Some(i));
                let answers = if ordered {
                    events.sweep_dense::<M, true>(n, lo, span + 1, bottom, top)
                } else {
                    events.sweep_dense::<M, false>(n, lo, span + 1, bottom, top)
                };
                if events.times.is_empty() {
                    return answers;
                }
                events
                    .times
                    .resize(events.rectangles.len(), events.points.len());
                let start = events.times.partition_point(|&t| t == n);
                if start == answers.len() {
                    return answers;
                }
                return events.execute::<M, false>(Some((start, answers)));
            }
        }
        events
            .times
            .resize(events.rectangles.len(), events.points.len());
        events.execute::<M, false>(None)
    }
}

impl<X, Y, M> Clone for RectangleAddPointGet<X, Y, M>
where
    X: Clone,
    Y: Clone,
    M: AbelianGroup,
{
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<X, Y, M> Debug for RectangleAddPointGet<X, Y, M>
where
    M: AbelianGroup,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RectangleAddPointGet")
            .field("points", &self.0.points.len())
            .field("rectangles", &self.0.rectangles.len())
            .finish_non_exhaustive()
    }
}

impl<X, Y, M> Default for RectangleAddPointGet<X, Y, M>
where
    M: AbelianGroup,
{
    fn default() -> Self {
        Self::new()
    }
}

impl<X, Y, M> RectangleAddPointGet<X, Y, M>
where
    M: AbelianGroup,
{
    pub fn new() -> Self {
        Self::with_capacity(0, 0)
    }

    pub fn with_capacity(additions: usize, queries: usize) -> Self {
        Self(Events {
            points: Vec::with_capacity(queries),
            rectangles: Vec::with_capacity(additions),
            weights: Vec::with_capacity(additions),
            times: Vec::with_capacity(queries),
        })
    }
}

impl<X, Y, M> RectangleAddPointGet<X, Y, M>
where
    X: Bounded + Ord + Copy,
    Y: Bounded + Ord + Copy,
    M: AbelianGroup,
{
    pub fn add<R, S>(&mut self, x: R, y: S, weight: M::T)
    where
        R: RangeBoundsExt<X>,
        S: RangeBoundsExt<Y>,
    {
        self.0.rectangles.push(rectangle(x, y));
        self.0.weights.push(weight);
    }

    pub fn query(&mut self, x: X, y: Y) -> usize {
        self.0.points.push((x, y));
        self.0.times.push(self.0.rectangles.len());
        self.0.times.len() - 1
    }

    pub fn execute(self) -> Vec<M::T>
    where
        X: RadixSortKey,
        Y: RadixSortKey,
    {
        self.0.execute::<M, true>(None)
    }
}

/// Folds weights of points at or below each query in all three coordinates.
/// The total number of points and queries must fit in `u32`.
pub fn dominance_fold_3d<K, M>(points: &[(K, K, K, M::T)], queries: &[(K, K, K)]) -> Vec<M::T>
where
    K: RadixSortKey,
    M: AbelianMonoid,
{
    let n = points.len();
    let len = n + queries.len();
    let mut order: Vec<_> = points
        .iter()
        .map(|p| p.0)
        .chain(queries.iter().map(|q| q.0))
        .zip(0..len as u32)
        .collect();
    // Stable sorts put points before queries at ties, including on the other axes.
    order.radix_sort_by_key(|e| e.0);
    let axes = Axes::new(order.iter().zip(0..len as u32).map(|(&(_, i), rank)| {
        let i = i as usize;
        if i < n {
            (points[i].1, points[i].2, rank)
        } else {
            (queries[i - n].1, queries[i - n].2, rank)
        }
    }));
    let mut sums = Dominance::<K, M> {
        points,
        queries,
        order,
        answers: vec![M::unit(); queries.len()],
        ranks: vec![0; len],
        scratch: Axes {
            x: Vec::new(),
            y: Vec::new(),
        },
    };
    sums.divide(axes, 0..len);
    sums.answers
}

fn rectangle<X, Y, R, S>(x: R, y: S) -> (X, X, Y, Y)
where
    R: RangeBoundsExt<X>,
    S: RangeBoundsExt<Y>,
    X: Bounded + Copy + Ord,
    Y: Bounded + Copy + Ord,
{
    if let (Some(x), Some(y)) = (
        x.to_range_inclusive_checked(),
        y.to_range_inclusive_checked(),
    ) {
        (*x.start(), *x.end(), *y.start(), *y.end())
    } else {
        (X::maximum(), X::minimum(), Y::maximum(), Y::minimum())
    }
}

// Checking every pair beats sorting until there are about `limit` pairs per event.
fn direct(changes: usize, queries: usize, limit: usize) -> bool {
    changes.saturating_mul(queries) <= limit * (changes + queries)
}

#[derive(Clone)]
struct Events<X, Y, T> {
    points: Vec<(X, Y)>,
    rectangles: Vec<(X, X, Y, Y)>,
    weights: Vec<T>,
    // Number of additions visible to each query. For point additions, delay
    // filling a run until the next addition so a static batch needs no times.
    times: Vec<usize>,
}

impl<X, Y, T> Events<X, Y, T>
where
    X: RadixSortKey,
    Y: RadixSortKey,
    T: Clone,
{
    fn execute<M, const DUAL: bool>(&self, initial: Option<(usize, Vec<T>)>) -> Vec<T>
    where
        M: AbelianGroup<T = T>,
    {
        let Some(&first) = self.times.first() else {
            return Vec::new();
        };
        let last = *self.times.last().unwrap();
        let points = |range: Range<usize>| {
            Axes::new(range.map(|i| {
                let (x, y) = self.points[i];
                (x, y, i as u32)
            }))
        };
        let rectangles = |range: Range<usize>| {
            // Stable sorting places lower edges before inclusive upper edges at ties.
            let edges = |side: u32| {
                range.clone().filter_map(move |i| {
                    let (l, r, d, u) = self.rectangles[i];
                    if l > r || d > u {
                        return None;
                    }
                    let (x, y) = if side == 0 { (l, d) } else { (r, u) };
                    Some((x, y, 2 * i as u32 + side))
                })
            };
            Axes::new(edges(0).chain(edges(1)))
        };
        let skip = initial.is_some();
        let (start, mut answers) =
            initial.unwrap_or_else(|| (0, vec![M::unit(); self.times.len()]));
        if self.try_direct::<M, DUAL>(
            if skip { first } else { 0 },
            start..self.times.len(),
            &mut answers,
        ) {
            return answers;
        }
        let mut p = if skip {
            points(first..last)
        } else {
            points(0..if DUAL { self.points.len() } else { first })
        };
        let mut r = rectangles(start..if DUAL { first } else { self.rectangles.len() });
        let mut sweep = Sweep::<_, _, M> {
            events: self,
            answers,
            positions: vec![0; self.points.len()],
            bounds: vec![[0; 2]; self.rectangles.len()],
            scratch: Axes {
                x: Vec::new(),
                y: Vec::new(),
            },
            left: if DUAL {
                Vec::new()
            } else {
                vec![M::unit(); self.rectangles.len()]
            },
        };
        if !skip {
            sweep.cross::<DUAL>(&p, &r);
        }
        if first < last {
            if DUAL {
                r = rectangles(first..last);
            } else if !skip {
                p = points(first..last);
            }
            sweep.divide::<DUAL>(p, r, first, start..self.times.len());
        }
        sweep.answers
    }

    fn try_direct<M, const DUAL: bool>(
        &self,
        base: usize,
        queries: Range<usize>,
        answers: &mut [T],
    ) -> bool
    where
        M: AbelianGroup<T = T>,
    {
        let changes = self.times[queries.end - 1] - base;
        if !direct(changes, queries.len(), 128) {
            return false;
        }
        for i in queries {
            let range = base..self.times[i];
            let weights = &self.weights[range.clone()];
            let mut sum = M::unit();
            if DUAL {
                let (x, y) = self.points[i];
                for (&(l, r, d, u), w) in self.rectangles[range].iter().zip(weights) {
                    if (l <= x) & (x <= r) & (d <= y) & (y <= u) {
                        M::operate_assign(&mut sum, w);
                    }
                }
            } else {
                let (l, r, d, u) = self.rectangles[i];
                for (&(x, y), w) in self.points[range].iter().zip(weights) {
                    if (l <= x) & (x <= r) & (d <= y) & (y <= u) {
                        M::operate_assign(&mut sum, w);
                    }
                }
            }
            M::operate_assign(&mut answers[i], &sum);
        }
        true
    }

    fn sweep_dense<M, const ORDERED: bool>(
        &self,
        n: usize,
        lo: X,
        size: usize,
        bottom: Y,
        top: Y,
    ) -> Vec<T>
    where
        M: AbelianGroup<T = T>,
        X: DiscreteSteps<usize>,
        Y: DiscreteSteps<usize>,
    {
        let rank = |x: X, inc: usize| {
            if x < lo {
                0
            } else {
                X::steps_between(&lo, &x).unwrap_or(size).min(size - inc) + inc
            }
        };
        let q = self.rectangles.len();
        let mut bounds = Vec::with_capacity(q);
        let mut lower = Vec::new();
        for (i, &(l, r, d, u)) in self.rectangles.iter().enumerate() {
            if l <= r && d <= u && u >= bottom && d <= top {
                bounds.push((rank(l, 0) as u32, rank(r, 1) as u32));
                if d > bottom {
                    lower.push(i);
                }
            } else {
                bounds.push((0, 0));
            }
        }
        for &i in &lower {
            bounds.push(bounds[i]);
        }
        let queries = || {
            self.rectangles.iter().map(|r| r.3).chain(
                lower
                    .iter()
                    .map(|&i| Y::backward_delta(self.rectangles[i].2)),
            )
        };
        let sweep = DenseSweep {
            events: self,
            n,
            lo,
            size,
            bounds: &bounds,
        };
        let mut answers = if let Some(span) = Y::steps_between(&bottom, &top)
            && span <= n
        {
            let index = |y| Y::steps_between(&bottom, &y).unwrap();
            let query_indices = || queries().map(|y| index(y.clamp(bottom, top)));
            let mut ends = vec![[0u32; 2]; span + 1];
            for &(_, y) in &self.points[..n] {
                ends[index(y)][0] += 1;
            }
            for i in query_indices() {
                ends[i][1] += 1;
            }
            let mut prefix = [0; 2];
            for entry in &mut ends {
                prefix[0] += entry[0];
                prefix[1] += entry[1];
                *entry = prefix;
            }
            // Record the number of visible points before reusing the offsets as cursors.
            let mut order = vec![(0, 0); bounds.len()];
            for (i, j) in query_indices().enumerate() {
                let end = &mut ends[j];
                end[1] -= 1;
                order[end[1] as usize] = (end[0], i as u32);
            }
            let mut values = vec![0; n];
            for (i, &(_, y)) in self.points[..n].iter().enumerate() {
                let end = &mut ends[index(y)][0];
                *end -= 1;
                values[*end as usize] = i as u32;
            }
            sweep.run::<M, _, ORDERED>(&order, |j| values[j], |j, limit| j < limit as usize)
        } else {
            let mut values: Vec<_> = self.points[..n]
                .iter()
                .map(|p| p.1)
                .zip(0..n as u32)
                .collect();
            let mut order = Vec::with_capacity(bounds.len());
            order.extend(queries().zip(0..));
            values.radix_sort_by_key(|e| e.0);
            order.radix_sort_by_key(|e| e.0);
            sweep.run::<M, _, ORDERED>(&order, |j| values[j].1, |j, bound| values[j].0 <= bound)
        };
        for (i, &k) in lower.iter().enumerate() {
            answers[k] = M::rinv_operate(&answers[k], &answers[q + i]);
        }
        answers.truncate(q);
        answers
    }
}

struct DenseSweep<'a, X, Y, T> {
    events: &'a Events<X, Y, T>,
    n: usize,
    lo: X,
    size: usize,
    bounds: &'a [(u32, u32)],
}

impl<X, Y, T> DenseSweep<'_, X, Y, T>
where
    X: DiscreteSteps<usize>,
    T: Clone,
{
    fn run<M, K, const ORDERED: bool>(
        &self,
        order: &[(K, u32)],
        position: impl Fn(usize) -> u32,
        visible: impl Fn(usize, K) -> bool,
    ) -> Vec<T>
    where
        M: AbelianGroup<T = T>,
        K: Copy,
    {
        let small = self.size <= 4096;
        // Extra layers save prefix reads but rewrite a whole block on every addition.
        match size_of::<T>() {
            ..=8 if small => self.fold::<M, _, ORDERED, 16, 3, 0>(order, position, visible),
            ..=8 => self.fold::<M, _, ORDERED, 16, 4, 0>(order, position, visible),
            9..=16 if small => self.fold::<M, _, ORDERED, 8, 4, 16>(order, position, visible),
            9..=16 => self.fold::<M, _, ORDERED, 8, 6, 16>(order, position, visible),
            _ if order.len() / 2 >= self.n => {
                self.fold::<M, _, ORDERED, 8, 4, 0>(order, position, visible)
            }
            _ if self.size * size_of::<T>() <= 256 * 1024 => {
                self.fold::<M, _, ORDERED, 4, 4, 0>(order, position, visible)
            }
            _ => self.fold::<M, _, ORDERED, 8, 1, 0>(order, position, visible),
        }
    }

    fn fold<M, K, const ORDERED: bool, const WIDTH: usize, const DEPTH: usize, const MASK: usize>(
        &self,
        order: &[(K, u32)],
        position: impl Fn(usize) -> u32,
        visible: impl Fn(usize, K) -> bool,
    ) -> Vec<T>
    where
        M: AbelianGroup<T = T>,
        K: Copy,
    {
        let mut size = self.size;
        let bounds = self.bounds;
        // Each block stores the exclusive prefixes of its children.
        #[repr(align(64))]
        #[derive(Clone)]
        struct Block<T, const W: usize>([T; W]);
        let mut layers: [Vec<Block<T, WIDTH>>; DEPTH] = std::array::from_fn(|_| {
            size /= WIDTH;
            vec![Block(std::array::from_fn(|_| M::unit())); size + 1]
        });
        let mut tree = BinaryIndexedTree::<M>::new(size);
        let mut answers = vec![M::unit(); order.len()];
        let mut j = 0;
        for (i, &(bound, k)) in order.iter().enumerate() {
            if let Some(&(_, next)) = order.get(i + 16) {
                prefetch_block(&bounds[next as usize]);
                prefetch_block(&answers[next as usize]);
            }
            if let Some(&(_, next)) = order.get(i + 10) {
                let (a, b) = bounds[next as usize];
                for x in [a, b] {
                    prefetch_block(&layers[0][x as usize / WIDTH].0[x as usize % WIDTH]);
                }
            }
            while j < self.n && visible(j, bound) {
                let p = position(j) as usize;
                if j + 10 < self.n {
                    let next = position(j + 10);
                    prefetch_block(&self.events.weights[next as usize]);
                    if ORDERED {
                        prefetch_block(&layers[0][next as usize / WIDTH]);
                    } else {
                        prefetch_block(&self.events.points[next as usize]);
                    }
                }
                let value = self.events.weights[p].clone();
                let unit = M::unit();
                // MASK is zero for comparisons or twice WIDTH for a sliding window of addends.
                let mask: [T; MASK] = std::array::from_fn(|i| {
                    if i < WIDTH {
                        unit.clone()
                    } else {
                        value.clone()
                    }
                });
                let mut index = if ORDERED {
                    p
                } else {
                    X::steps_between(&self.lo, &self.events.points[p].0).unwrap()
                };
                for layer in &mut layers {
                    for (k, x) in layer[index / WIDTH].0.iter_mut().enumerate() {
                        let add = if MASK > 0 {
                            &mask[WIDTH - 1 + k - index % WIDTH]
                        } else if k > index % WIDTH {
                            &value
                        } else {
                            &unit
                        };
                        *x = M::operate(x, add);
                    }
                    index /= WIDTH;
                }
                // The top tree is queried only for complete blocks.
                if index < size {
                    tree.update(index, value);
                }
                j += 1;
            }
            let (l, r) = bounds[k as usize];
            let (mut l, mut r) = (l as usize, r as usize);
            let (mut a, mut b) = (M::unit(), M::unit());
            for layer in &layers {
                M::operate_assign(&mut a, &layer[l / WIDTH].0[l % WIDTH]);
                M::operate_assign(&mut b, &layer[r / WIDTH].0[r % WIDTH]);
                l /= WIDTH;
                r /= WIDTH;
            }
            if size > 0 {
                M::operate_assign(&mut a, &tree.accumulate0(l));
                M::operate_assign(&mut b, &tree.accumulate0(r));
            }
            answers[k as usize] = M::rinv_operate(&b, &a);
        }
        answers
    }
}

struct Axes<X, Y> {
    x: Vec<(X, u32)>,
    y: Vec<(Y, u32)>,
}

impl<X, Y> Axes<X, Y>
where
    X: RadixSortKey,
    Y: RadixSortKey,
{
    fn new(entries: impl Iterator<Item = (X, Y, u32)>) -> Self {
        let capacity = entries.size_hint().1.unwrap_or_default();
        let mut x = Vec::with_capacity(capacity);
        let mut y = Vec::with_capacity(capacity);
        for (a, b, i) in entries {
            x.push((a, i));
            y.push((b, i));
        }
        x.radix_sort_by_key(|e| e.0);
        y.radix_sort_by_key(|e| e.0);
        Self { x, y }
    }

    fn split(&mut self, at: usize, scratch: &mut Axes<X, Y>) -> Self {
        Self {
            x: split(&mut self.x, at, &mut scratch.x),
            y: split(&mut self.y, at, &mut scratch.y),
        }
    }
}

fn split<K>(v: &mut Vec<(K, u32)>, at: usize, scratch: &mut Vec<(K, u32)>) -> Vec<(K, u32)>
where
    K: Copy,
{
    if v.is_empty() {
        return Vec::new();
    }
    scratch.resize(v.len(), v[0]);
    let mut left = 0;
    for i in 0..v.len() {
        let e = v[i];
        // Only the chosen side advances. Both subsequences stay sorted.
        v[left] = e;
        scratch[i - left] = e;
        left += ((e.1 as usize) < at) as usize;
    }
    let right = scratch[..v.len() - left].to_vec();
    v.truncate(left);
    right
}

struct Sweep<'a, X, Y, M>
where
    M: AbelianGroup,
{
    events: &'a Events<X, Y, M::T>,
    answers: Vec<M::T>,
    positions: Vec<u32>,
    bounds: Vec<[u32; 2]>,
    scratch: Axes<X, Y>,
    left: Vec<M::T>,
}

impl<X, Y, M> Sweep<'_, X, Y, M>
where
    X: RadixSortKey,
    Y: RadixSortKey,
    M: AbelianGroup,
{
    fn divide<const DUAL: bool>(
        &mut self,
        mut p: Axes<X, Y>,
        mut r: Axes<X, Y>,
        base: usize,
        queries: Range<usize>,
    ) {
        let events = self.events;
        let last = events.times[queries.end - 1];
        if last == base {
            return;
        }
        if events.try_direct::<M, DUAL>(base, queries.clone(), &mut self.answers) {
            return;
        }
        if events.times[queries.start] == last {
            self.cross::<DUAL>(&p, &r);
            return;
        }
        let mid = queries.start.midpoint(queries.end);
        let cut = events.times[mid - 1];
        let (points, rectangles) = if DUAL { (mid, cut) } else { (cut, mid) };
        let right_p = p.split(points, &mut self.scratch);
        let right_r = r.split(2 * rectangles, &mut self.scratch);
        // Only additions on the left can affect queries across the cut.
        if DUAL {
            self.cross::<DUAL>(&right_p, &r);
        } else {
            self.cross::<DUAL>(&p, &right_r);
        }
        self.divide::<DUAL>(p, r, base, queries.start..mid);
        self.divide::<DUAL>(right_p, right_r, cut, mid..queries.end);
    }

    fn cross<const DUAL: bool>(&mut self, p: &Axes<X, Y>, r: &Axes<X, Y>) {
        let mut j = 0;
        for &(y, edge) in &r.y {
            while j < p.y.len() && ((p.y[j].0 < y) | ((edge & 1 == 1) & (p.y[j].0 == y))) {
                j += 1;
            }
            self.bounds[edge as usize / 2][edge as usize % 2] = j as u32;
        }
        for (i, &(_, k)) in p.y.iter().enumerate() {
            self.positions[k as usize] = i as u32;
        }
        let mut j = 0;
        if DUAL {
            let mut diff = DifferenceTree::<M>::new(p.y.len() + 1);
            for (t, &(x, k)) in p.x.iter().enumerate() {
                if let Some(&(_, next)) = p.x.get(t + 40) {
                    prefetch_block(&self.positions[next as usize]);
                    prefetch_block(&self.answers[next as usize]);
                }
                while j < r.x.len() && ((r.x[j].0 < x) | ((r.x[j].1 & 1 == 0) & (r.x[j].0 == x))) {
                    if let Some(&(_, next)) = r.x.get(j + 32) {
                        prefetch_block(&self.bounds[next as usize / 2]);
                        prefetch_block(&self.events.weights[next as usize / 2]);
                    }
                    let edge = r.x[j].1 as usize;
                    let [d, u] = self.bounds[edge / 2];
                    let w = &self.events.weights[edge / 2];
                    let neg = M::inverse(w);
                    let (start, end) = if edge.is_multiple_of(2) {
                        (w, &neg)
                    } else {
                        (&neg, w)
                    };
                    diff.add(d as usize, start);
                    diff.add(u as usize, end);
                    j += 1;
                }
                let value = diff.prefix(self.positions[k as usize] as usize + 1);
                M::operate_assign(&mut self.answers[k as usize], &value);
            }
        } else {
            let mut tree = BinaryIndexedTree::<M>::new(p.y.len());
            for (t, &(x, edge)) in r.x.iter().enumerate() {
                if let Some(&(_, next)) = r.x.get(t + 40) {
                    prefetch_block(&self.bounds[next as usize / 2]);
                    prefetch_block(&self.answers[next as usize / 2]);
                    prefetch_block(&self.left[next as usize / 2]);
                }
                while j < p.x.len() && ((p.x[j].0 < x) | ((edge & 1 == 1) & (p.x[j].0 == x))) {
                    if let Some(&(_, next)) = p.x.get(j + 32) {
                        prefetch_block(&self.positions[next as usize]);
                        prefetch_block(&self.events.weights[next as usize]);
                    }
                    let i = p.x[j].1 as usize;
                    tree.update(self.positions[i] as usize, self.events.weights[i].clone());
                    j += 1;
                }
                let i = edge as usize / 2;
                let [d, u] = self.bounds[i];
                let value =
                    M::rinv_operate(&tree.accumulate0(u as usize), &tree.accumulate0(d as usize));
                if edge.is_multiple_of(2) {
                    self.left[i] = value;
                } else {
                    M::operate_assign(
                        &mut self.answers[i],
                        &M::rinv_operate(&value, &self.left[i]),
                    );
                }
            }
        }
    }
}

// A rectangle contributes four changes to the difference array. Store block
// totals so each change touches one cell per level, delaying folds until reads.
struct DifferenceTree<M>
where
    M: AbelianMonoid,
{
    layers: [Vec<[M::T; 16]>; 4],
    top: BinaryIndexedTree<M>,
}

impl<M> DifferenceTree<M>
where
    M: AbelianMonoid,
{
    fn new(mut n: usize) -> Self {
        let layers = std::array::from_fn(|_| {
            n /= 16;
            vec![std::array::from_fn(|_| M::unit()); n + 1]
        });
        Self {
            layers,
            top: BinaryIndexedTree::new(n + 1),
        }
    }

    #[inline]
    fn add(&mut self, mut i: usize, w: &M::T) {
        for layer in &mut self.layers {
            M::operate_assign(&mut layer[i / 16][i % 16], w);
            i /= 16;
        }
        self.top.update(i, w.clone());
    }

    #[inline]
    fn prefix(&self, mut end: usize) -> M::T {
        let mut total = M::unit();
        for layer in &self.layers {
            for (i, x) in layer[end / 16].iter().enumerate() {
                if i < end % 16 {
                    M::operate_assign(&mut total, x);
                }
            }
            end /= 16;
        }
        M::operate(&total, &self.top.accumulate0(end))
    }
}

struct Dominance<'a, K, M>
where
    M: AbelianMonoid,
{
    points: &'a [(K, K, K, M::T)],
    queries: &'a [(K, K, K)],
    order: Vec<(K, u32)>,
    answers: Vec<M::T>,
    ranks: Vec<u32>,
    scratch: Axes<K, K>,
}

impl<K, M> Dominance<'_, K, M>
where
    K: RadixSortKey,
    M: AbelianMonoid,
{
    fn divide(&mut self, mut axes: Axes<K, K>, range: Range<usize>) {
        let n = self.points.len();
        if range.len() <= 32 {
            for i in range.clone() {
                let j = self.order[i].1 as usize;
                if j < n {
                    continue;
                }
                let (_, y, z) = self.queries[j - n];
                for &(_, p) in &self.order[range.start..i] {
                    if let Some((_, py, pz, w)) = self.points.get(p as usize)
                        && *py <= y
                        && *pz <= z
                    {
                        M::operate_assign(&mut self.answers[j - n], w);
                    }
                }
            }
            return;
        }
        let mid = range.start.midpoint(range.end);
        for (i, &(_, k)) in axes.y.iter().enumerate() {
            self.ranks[k as usize] = i as u32;
        }
        let mut tree = BinaryIndexedTree::<M>::new(range.len());
        for &(_, k) in &axes.x {
            let k = k as usize;
            let i = self.order[k].1 as usize;
            if k < mid && i < n {
                tree.update(self.ranks[k] as usize, self.points[i].3.clone());
            } else if k >= mid && i >= n {
                M::operate_assign(
                    &mut self.answers[i - n],
                    &tree.accumulate0(self.ranks[k] as usize),
                );
            }
        }
        let right = axes.split(mid, &mut self.scratch);
        self.divide(axes, range.start..mid);
        self.divide(right, mid..range.end);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{algebra::AdditiveOperation, rand, tools::Xorshift};

    #[test]
    fn test_point_add_rectangle_fold() {
        let mut rng = Xorshift::default();
        for n in [0, 1, 63, 129, 512, 1025] {
            for (initial, sparse, burst) in [
                (0, true, false),
                (n / 2, false, false),
                (n / 2, false, true),
                (n / 2, true, true),
                (n, true, false),
            ] {
                rand!(rng, mut points: [(-8i128..=8, -8i128..=8, -100i64..=100); n]);
                if n > 0 {
                    points[0].1 = i128::MIN;
                    if sparse {
                        points[0].0 = i128::MIN;
                        points[0].2 = rng.random(1..=100);
                    }
                }
                if n > 1 && sparse {
                    points[n - 1].0 = i128::MAX;
                }
                let mut fold = PointAddRectangleFold::<_, _, AdditiveOperation<i64>>::new();
                for &(x, y, w) in &points[..initial] {
                    fold.add(x, y, w);
                }
                let mut expected = Vec::new();
                if initial > 0 {
                    fold.query(..i128::MIN, ..);
                    expected.push(0);
                }
                for (i, &(x, y, w)) in points.iter().enumerate() {
                    if i >= initial {
                        fold.add(x, y, w);
                    }
                    // Many queries at one time also reach the sweep in the recursion.
                    let repeat = match i.wrapping_sub(initial) {
                        255 | 256 if burst => 1024,
                        0..=1025 if burst => 0,
                        _ => 1,
                    };
                    for (a, b) in [
                        (i128::MIN..=x, -8..=y),
                        (x..=i128::MAX, y..=8),
                        (-8..=8, i128::MIN..=8),
                        (x.max(0)..=-1, y..=y),
                        (-8..=8, y.max(0)..=-1),
                    ] {
                        let sum = points[..initial.max(i + 1)]
                            .iter()
                            .filter(|(x, y, _)| a.contains(x) && b.contains(y))
                            .map(|p| p.2)
                            .sum();
                        for _ in 0..repeat {
                            let j = fold.query(a.clone(), b.clone());
                            assert_eq!(j, expected.len());
                            expected.push(sum);
                        }
                    }
                }
                assert_eq!(fold.execute(), expected);
            }
        }
    }

    #[test]
    fn test_rectangle_add_point_get() {
        let mut rng = Xorshift::default();
        for n in [0, 1, 16, 256, 4096, 65536, 65537] {
            let mut get = RectangleAddPointGet::<_, _, AdditiveOperation<i64>>::new();
            get.add(0..n, 0..n, 2);
            get.add(0..n, n..n, 7);
            for i in 0..n {
                get.query(i, i);
            }
            let mut expected = vec![2; n];
            let mut answers = expected.clone();
            // Enough additions after the first queries to reach the sweep in the recursion.
            for _ in 0..129 {
                rand!(rng, l: 0..=n, r: l..=n, d: 0..=n, u: d..=n, w: -100i64..=100);
                get.add(l..r, d..u, w);
                let covered = l.max(d)..r.min(u);
                if !covered.is_empty() {
                    for v in &mut expected[covered] {
                        *v += w;
                    }
                }
            }
            for i in 0..n {
                get.query(i, i);
            }
            answers.append(&mut expected);
            assert_eq!(get.execute(), answers);
        }
        for n in [0, 1, 128, 512, 1025] {
            let mut get = RectangleAddPointGet::<_, _, AdditiveOperation<i64>>::new();
            let mut rectangles = Vec::new();
            let mut expected = Vec::new();
            for i in 0..n {
                rand!(rng, x: -8..=8, y: -8..=8);
                for _ in 0..((i + 1) % 5) {
                    let j = get.query(x, y);
                    assert_eq!(j, expected.len());
                    let mut sum = 0;
                    for &(l, d, r, u, w) in &rectangles {
                        if l <= x && x < r && d <= y && y < u {
                            sum += w;
                        }
                    }
                    expected.push(sum);
                }
                rand!(rng, r: -8..=8, u: -8..=8, w: -100i64..=100);
                let r = if (256..768).contains(&i) { x } else { r };
                get.add(x..r, y..u, w);
                rectangles.push((x, y, r, u, w));
            }
            assert_eq!(get.execute(), expected);
        }
    }

    #[test]
    fn test_dominance_fold_3d() {
        let mut rng = Xorshift::default();
        for n in [0, 1, 15, 16, 17, 31, 32, 33, 256, 1024] {
            for q in [0, 1, n, 2 * n] {
                rand!(rng,
                    mut points: [(-8..=8, -8..=8, -8..=8, -100i64..=100); n],
                    mut queries: [(-8..=8, -8..=8, -8..=8); q],
                );
                if n > 0 {
                    points[0] = (i32::MIN, i32::MAX, 0, 7);
                }
                if q > 0 {
                    queries[0] = (i32::MIN, i32::MAX, 0);
                }
                let expected: Vec<_> = queries
                    .iter()
                    .map(|&(x, y, z)| {
                        points
                            .iter()
                            .filter(|&&(a, b, c, _)| a <= x && b <= y && c <= z)
                            .map(|p| p.3)
                            .sum()
                    })
                    .collect();
                assert_eq!(
                    dominance_fold_3d::<_, AdditiveOperation<i64>>(&points, &queries),
                    expected
                );
            }
        }
    }

    #[test]
    fn test_point_add_upper_bound() {
        fn check<M>(rng: &mut Xorshift, n: usize, queries: usize, weight: impl Fn(i64) -> M::T)
        where
            M: AbelianGroup<T: Debug + PartialEq>,
        {
            let high = i64::from(u32::MAX);
            let cases = [(-5, -10, 10), (0, 0, high), (1, high, high), (2, 0, high)];
            let case_count = match n {
                ..=4096 => 4,
                4097..=131073 => 3,
                _ => 1,
            };
            for &(offset, low, high) in &cases[..case_count] {
                let width = if offset == 2 { 3 * n } else { n };
                rand!(rng, keys: [low..=high; n]);
                let points: Vec<_> = keys
                    .into_iter()
                    .enumerate()
                    .map(|(i, y)| match offset {
                        // Sorted, but with a duplicate and a gap.
                        -5 => (if i == 1 { 0 } else { i }, y),
                        0 => (i, y),
                        1 => (n - 1 - i, y),
                        _ => (rng.random(0..width), y),
                    })
                    .collect();
                let mut fold = PointAddRectangleFold::<_, _, M>::new();
                for &(x, y) in &points {
                    fold.add(x as i32 + offset, y, weight(y));
                }
                let mut expected = Vec::new();
                for q in 0..queries {
                    rand!(rng, l: 0..=width, r: l..=width, u: low..=high);
                    let (l, r, u) = match q {
                        0 | 1 => (0, width, high),
                        2 => (0, width, 0),
                        3 => (0, 0, high),
                        4 => (0, width, high + 2),
                        _ if q % 2 == 0 && n > 0 => (l, r, points[rng.random(0..n)].1),
                        _ => (l, r, u),
                    };
                    let d = match q {
                        4 => high + 2,
                        _ if q > 3 && q % 3 == 0 => 0,
                        _ => i64::MIN,
                    };
                    if q == 0 {
                        fold.query(.., ..);
                    } else if q == 3 {
                        fold.query(offset - 2..offset, d..=u);
                    } else {
                        fold.query(l as i32 + offset..r as i32 + offset, d..=u);
                    }
                    let mut sum = M::unit();
                    for &(x, y) in &points {
                        if (l..r).contains(&x) && (d..=u).contains(&y) {
                            M::operate_assign(&mut sum, &weight(y));
                        }
                    }
                    expected.push(sum);
                }
                if offset < 2 {
                    fold.add(0, 0, weight(1));
                }
                if offset == 1 {
                    fold.query(.., ..);
                    let mut sum = weight(1);
                    for &(_, y) in &points {
                        M::operate_assign(&mut sum, &weight(y));
                    }
                    expected.push(sum);
                }
                assert_eq!(fold.execute(), expected);
            }
        }
        type A<T> = AdditiveOperation<T>;
        let mut rng = Xorshift::default();
        // The weight size, the width of x and the number of queries per point select the layers.
        for n in [
            0, 1, 15, 16, 17, 255, 256, 257, 4095, 4096, 65535, 65536, 131073,
        ] {
            check::<A<i64>>(&mut rng, n, 32, |y| 256 * y + 1);
        }
        for n in [
            9, 63, 64, 65, 127, 128, 129, 511, 512, 513, 4095, 4096, 32768, 262145,
        ] {
            check::<(A<i32>, A<i64>)>(&mut rng, n, if n == 9 { 129 } else { 32 }, |y| (1, 256 * y));
        }
        for (n, queries) in [
            (128, 128),
            (128, 256),
            (129, 1025),
            (10922, 32),
            (10923, 32),
        ] {
            check::<(A<i32>, A<i64>, A<i64>)>(&mut rng, n, queries, |y| (1, 256 * y, y));
        }
    }
}
