use super::{Bounded, IntBase, RadixSortKey, SliceSortExt, Zero};
use std::{
    mem::swap,
    ops::{Add, Mul, Range},
};

pub trait LiChaoLine<X>: Copy {
    type Output: Bounded + Copy + Ord;

    fn infinity() -> Self;
    fn evaluate(&self, x: X) -> Self::Output;
}

impl<X, Y> LiChaoLine<X> for (X, Y)
where
    X: Copy + Into<Y> + Zero,
    Y: Bounded + Copy + Ord + Add<Output = Y> + Mul<Output = Y>,
{
    type Output = Y;

    fn infinity() -> Self {
        (X::zero(), Y::maximum())
    }

    fn evaluate(&self, x: X) -> Self::Output {
        self.0.into() * x.into() + self.1
    }
}

enum Branch {
    Left,
    Right,
}

fn place_line<X, L>(
    current: &mut L,
    candidate: &mut L,
    left: X,
    middle: X,
    right: X,
    candidate_left: L::Output,
    candidate_right: L::Output,
) -> Option<(Branch, L::Output, L::Output)>
where
    X: Copy,
    L: LiChaoLine<X>,
{
    let current_left = current.evaluate(left);
    let current_right = current.evaluate(right);
    if candidate_left < current_left {
        if candidate_right < current_right {
            swap(current, candidate);
            return None;
        }
        let candidate_middle = candidate.evaluate(middle);
        let current_middle = current.evaluate(middle);
        if candidate_middle < current_middle {
            swap(current, candidate);
            Some((Branch::Right, current_middle, current_right))
        } else {
            Some((Branch::Left, candidate_left, candidate_middle))
        }
    } else if candidate_right < current_right {
        let candidate_middle = candidate.evaluate(middle);
        let current_middle = current.evaluate(middle);
        if candidate_middle < current_middle {
            swap(current, candidate);
            Some((Branch::Left, current_left, current_middle))
        } else {
            Some((Branch::Right, candidate_middle, candidate_right))
        }
    } else {
        None
    }
}

#[derive(Debug, Clone)]
struct LiChaoSegment<X, L> {
    range: Range<X>,
    line: L,
}

impl<X, L> LiChaoSegment<X, L>
where
    X: Copy + Ord,
    L: LiChaoLine<X>,
{
    fn evaluate(&self, x: X) -> L::Output {
        if self.range.contains(&x) {
            self.line.evaluate(x)
        } else {
            L::infinity().evaluate(x)
        }
    }

    fn covers(&self, left: X, right: X) -> bool {
        self.range.start == left && self.range.end == right
    }
}

#[derive(Debug, Clone)]
struct LiChaoNode<X, L> {
    segment: LiChaoSegment<X, L>,
    children: [u32; 2],
}

/// Online point queries on a fixed domain. Use `RangeLiChaoTree` for interval minima or shifts.
#[derive(Debug, Clone)]
pub struct LiChaoTree<X, L> {
    range: Range<X>,
    nodes: Vec<LiChaoNode<X, L>>,
}

impl<X, L> LiChaoTree<X, L>
where
    X: IntBase,
    L: LiChaoLine<X>,
{
    pub fn new(range: Range<X>) -> Self {
        assert!(range.start < range.end);
        Self {
            range: range.clone(),
            nodes: vec![LiChaoNode {
                segment: LiChaoSegment {
                    range,
                    line: L::infinity(),
                },
                children: [!0; 2],
            }],
        }
    }

    fn push_node(&mut self, segment: LiChaoSegment<X, L>) -> u32 {
        let index = self.nodes.len() as u32;
        self.nodes.push(LiChaoNode {
            segment,
            children: [!0; 2],
        });
        index
    }

    pub fn add_line(&mut self, line: L) {
        self.add_segment_at(
            0,
            LiChaoSegment {
                range: self.range.clone(),
                line,
            },
            self.range.start,
            self.range.end,
        );
    }

    pub fn add_segment(&mut self, range: Range<X>, line: L) {
        assert!(self.range.start <= range.start && range.end <= self.range.end);
        if range.start < range.end {
            self.add_segment_at(
                0,
                LiChaoSegment { range, line },
                self.range.start,
                self.range.end,
            );
        }
    }

    fn add_segment_at(
        &mut self,
        mut index: u32,
        mut segment: LiChaoSegment<X, L>,
        mut left: X,
        mut right: X,
    ) {
        loop {
            let last = right - X::one();
            let middle = if left == last {
                left
            } else {
                left.midpoint(last).min(last - X::one())
            };
            let split = middle + X::one();
            if self.nodes[index as usize].segment.covers(left, right) && segment.covers(left, right)
            {
                let candidate_left = segment.line.evaluate(left);
                let candidate_right = segment.line.evaluate(last);
                let child = match place_line(
                    &mut self.nodes[index as usize].segment.line,
                    &mut segment.line,
                    left,
                    middle,
                    last,
                    candidate_left,
                    candidate_right,
                ) {
                    None => return,
                    Some((Branch::Left, _, _)) => {
                        right = split;
                        segment.range.end = right;
                        0
                    }
                    Some((Branch::Right, _, _)) => {
                        left = split;
                        segment.range.start = left;
                        1
                    }
                };
                let next = self.nodes[index as usize].children[child];
                if next == !0 {
                    let next = self.push_node(segment);
                    self.nodes[index as usize].children[child] = next;
                    return;
                }
                index = next;
                continue;
            }
            let segment_right = segment.range.end - X::one();
            if self.nodes[index as usize]
                .segment
                .evaluate(segment.range.start)
                <= segment.line.evaluate(segment.range.start)
                && self.nodes[index as usize].segment.evaluate(segment_right)
                    <= segment.line.evaluate(segment_right)
            {
                return;
            }
            let current = &self.nodes[index as usize].segment;
            let current_left = current.range.start;
            let current_right = current.range.end - X::one();
            if current.line.evaluate(current_left) >= segment.evaluate(current_left)
                && current.line.evaluate(current_right) >= segment.evaluate(current_right)
            {
                self.nodes[index as usize].segment = segment;
                return;
            }
            if segment.covers(left, right) {
                swap(&mut self.nodes[index as usize].segment, &mut segment);
            }
            let child;
            if segment.range.end <= split {
                child = 0;
                right = split;
            } else if middle < segment.range.start {
                child = 1;
                left = split;
            } else {
                let right_segment = LiChaoSegment {
                    range: split..segment.range.end,
                    line: segment.line,
                };
                segment.range.end = split;
                let next = self.nodes[index as usize].children[0];
                if next == !0 {
                    let next = self.push_node(segment);
                    self.nodes[index as usize].children[0] = next;
                } else {
                    self.add_segment_at(next, segment, left, split);
                }
                let next = self.nodes[index as usize].children[1];
                if next == !0 {
                    let next = self.push_node(right_segment);
                    self.nodes[index as usize].children[1] = next;
                } else {
                    self.add_segment_at(next, right_segment, split, right);
                }
                return;
            }
            let next = self.nodes[index as usize].children[child];
            if next == !0 {
                let next = self.push_node(segment);
                self.nodes[index as usize].children[child] = next;
                return;
            }
            index = next;
        }
    }

    pub fn query_min(&self, x: X) -> Option<L::Output> {
        assert!(self.range.contains(&x));
        let infinity = L::infinity().evaluate(x);
        let mut result = infinity;
        let (mut index, mut left, mut right) = (0, self.range.start, self.range.end);
        while index != !0 {
            let node = &self.nodes[index as usize];
            result = result.min(node.segment.evaluate(x));
            let last = right - X::one();
            let middle = if left == last {
                left
            } else {
                left.midpoint(last).min(last - X::one())
            };
            let split = middle + X::one();
            if x <= middle {
                index = node.children[0];
                right = split;
            } else {
                index = node.children[1];
                left = split;
            }
        }
        (result != infinity).then_some(result)
    }
}

/// Use when all line or segment insertions and point queries are known in advance.
/// The total number of insertions and queries must be below 2^30.
#[derive(Debug, Clone)]
pub struct OfflineLiChaoTree<X, L> {
    lines: Vec<L>,
    // The low two bits of each operation index distinguish segment endpoints and queries.
    markers: Vec<(X, u32)>,
    queries: usize,
}

impl<X, L> Default for OfflineLiChaoTree<X, L> {
    fn default() -> Self {
        Self {
            lines: Vec::new(),
            markers: Vec::new(),
            queries: 0,
        }
    }
}

impl<X, L> OfflineLiChaoTree<X, L>
where
    X: RadixSortKey,
    L: LiChaoLine<X>,
{
    pub fn new() -> Self {
        Self::default()
    }

    /// `capacity` is the total number of insertions and queries.
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            lines: Vec::with_capacity(capacity),
            markers: Vec::with_capacity(2 * capacity),
            queries: 0,
        }
    }

    pub fn add_line(&mut self, line: L) {
        self.lines.push(line);
    }

    pub fn add_segment(&mut self, range: Range<X>, line: L) {
        let marker = ((self.lines.len() + self.queries) as u32) << 2;
        self.markers.push((range.start, marker));
        self.markers.push((range.end, marker | 1));
        self.lines.push(line);
    }

    pub fn query_min(&mut self, x: X) -> usize {
        let index = self.queries;
        self.markers
            .push((x, ((self.lines.len() + index) as u32) << 2 | 2));
        self.queries += 1;
        index
    }

    pub fn execute(self) -> Vec<Option<L::Output>> {
        if self.queries == 0 {
            return Vec::new();
        }
        let comparisons = self.queries as u64 * self.lines.len() as u64;
        if self.queries <= 64
            && self.markers.len() == self.queries
            && comparisons <= 32 * (self.lines.len() + self.queries) as u64
        {
            return self
                .markers
                .into_iter()
                .enumerate()
                .map(|(i, (x, marker))| {
                    self.lines[..(marker >> 2) as usize - i]
                        .iter()
                        .map(|line| line.evaluate(x))
                        .min()
                        .filter(|&value| value != L::infinity().evaluate(x))
                })
                .collect();
        }
        let mut markers = self.markers;
        // No coordinate denotes a line, one a query and two a segment.
        let mut positions = vec![[u32::MAX; 2]; self.lines.len() + self.queries];
        markers.radix_sort_by_key(|&(x, _)| x);

        let mut coordinates = Vec::with_capacity(self.queries.next_power_of_two() + 1);
        for (x, marker) in markers {
            let seen = coordinates.last() == Some(&x);
            let index = coordinates.len() - usize::from(seen);
            positions[(marker >> 2) as usize][(marker & 1) as usize] = index as u32;
            if marker & 2 != 0 && !seen {
                coordinates.push(x);
            }
        }
        coordinates.resize(
            coordinates.len().next_power_of_two() + 1,
            *coordinates.last().unwrap(),
        );

        let mut tree = IndexedLiChaoTree::new(&coordinates);
        let mut result = Vec::with_capacity(self.queries);
        let mut lines = self.lines.into_iter();
        let mut positions = positions.into_iter();
        while let Some(pair) = positions.next() {
            match pair {
                [u32::MAX, _] => tree.add_line(lines.next().unwrap()),
                [i, u32::MAX] => result.push(tree.query_min(i as usize)),
                [l, r] => tree.add_segment(l as usize..r as usize, lines.next().unwrap()),
            }
            // Once all lines are in, a dense tail can share a single sweep.
            if lines.len() == 0 && positions.len() >= tree.size.div_ceil(2) {
                tree.finish();
                for [i, _] in positions {
                    let index = i as usize;
                    let infinity = L::infinity().evaluate(coordinates[index]);
                    let value = tree.values[index];
                    result.push((value < infinity).then_some(value));
                }
                break;
            }
        }
        result
    }
}

/// Range minima and vertical shifts on a dense integer domain. Its length must fit in X.
/// Values, accumulated shifts and lines minus accumulated shifts must fit in Y, where
/// `Y::maximum()` is infinity.
#[derive(Debug, Clone)]
pub struct RangeLiChaoTree<X, Y> {
    range: Range<X>,
    nodes: Vec<RangeNode<X, Y>>,
}

impl<X, Y> RangeLiChaoTree<X, Y>
where
    X: IntBase + Into<Y>,
    Y: IntBase,
{
    pub fn new(range: Range<X>) -> Self
    where
        X: TryInto<usize>,
    {
        assert!(range.start < range.end);
        let len: usize = (range.end - range.start)
            .try_into()
            .ok()
            .expect("invalid length");
        Self {
            range,
            nodes: vec![
                RangeNode {
                    line: LiChaoLine::infinity(),
                    min: Y::maximum(),
                    add: Y::zero()
                };
                2 * len.next_power_of_two()
            ],
        }
    }

    pub fn add_line(&mut self, line: (X, Y)) {
        self.insert(1, self.range.start, self.range.end, line);
    }

    pub fn add_segment(&mut self, range: Range<X>, line: (X, Y)) {
        assert!(self.range.start <= range.start && range.end <= self.range.end);
        if !range.is_empty() {
            self.insert_range(1, self.range.start, self.range.end, range, line);
        }
    }

    /// Shifts the values already present in the range, leaving empty points empty.
    pub fn add_constant(&mut self, range: Range<X>, value: Y) {
        assert!(self.range.start <= range.start && range.end <= self.range.end);
        if !range.is_empty() {
            self.shift(1, self.range.start, self.range.end, &range, value);
        }
    }

    pub fn query_min(&self, range: Range<X>) -> Option<Y> {
        assert!(self.range.start <= range.start && range.end <= self.range.end);
        if range.is_empty() {
            return None;
        }
        let mut best = Y::maximum();
        let Range { start, end } = self.range;
        self.query(1, start, end, range, Y::zero(), &mut best);
        (best != Y::maximum()).then_some(best)
    }

    fn midpoint(l: X, r: X) -> X {
        l + (r - l) / (X::one() + X::one())
    }

    fn insert(&mut self, mut k: usize, mut l: X, mut r: X, mut line: (X, Y)) {
        loop {
            let node = &mut self.nodes[k];
            let last = r - X::one();
            let left = line.evaluate(l);
            let right = line.evaluate(last);
            node.min = node.min.min(left.min(right));
            let m = Self::midpoint(l, r);
            match place_line(&mut node.line, &mut line, l, m, last, left, right) {
                None => return,
                Some((Branch::Left, ..)) => {
                    k *= 2;
                    r = m;
                }
                Some((Branch::Right, ..)) => {
                    k = k * 2 + 1;
                    l = m;
                }
            }
            line.1 -= node.add;
        }
    }

    fn insert_range(&mut self, k: usize, l: X, r: X, range: Range<X>, mut line: (X, Y)) {
        if range.start == l && range.end == r {
            self.insert(k, l, r, line);
            return;
        }
        let node = &mut self.nodes[k];
        let left = line.evaluate(range.start);
        let right = line.evaluate(range.end - X::one());
        if node.line.evaluate(range.start) <= left
            && node.line.evaluate(range.end - X::one()) <= right
        {
            return;
        }
        node.min = node.min.min(left.min(right));
        line.1 -= node.add;
        let m = Self::midpoint(l, r);
        if range.start < m {
            self.insert_range(2 * k, l, m, range.start..m.min(range.end), line);
        }
        if m < range.end {
            self.insert_range(2 * k + 1, m, r, m.max(range.start)..range.end, line);
        }
    }

    fn shift(&mut self, k: usize, l: X, r: X, range: &Range<X>, value: Y) {
        let node = &mut self.nodes[k];
        if node.min == Y::maximum() {
            return;
        }
        if range.start <= l && r <= range.end {
            node.add += value;
            node.min += value;
            if node.line.1 != Y::maximum() {
                node.line.1 += value;
            }
            return;
        }
        let m = Self::midpoint(l, r);
        let delta = node.add;
        // A partial shift breaks the line at the boundary, so move it into both children first.
        if node.line.1 != Y::maximum() {
            let mut line = node.line;
            node.line = LiChaoLine::infinity();
            line.1 -= delta;
            self.insert(k * 2, l, m, line);
            self.insert(k * 2 + 1, m, r, line);
        }
        if range.start < m {
            self.shift(k * 2, l, m, range, value);
        }
        if m < range.end {
            self.shift(k * 2 + 1, m, r, range, value);
        }
        self.nodes[k].min = self.nodes[k * 2].min.min(self.nodes[k * 2 + 1].min) + delta;
    }

    fn query(&self, k: usize, l: X, r: X, range: Range<X>, delta: Y, best: &mut Y) {
        let node = &self.nodes[k];
        if node.min == Y::maximum() || node.min + delta >= *best {
            return;
        }
        if range.start == l && range.end == r {
            *best = node.min + delta;
            return;
        }
        if node.line.1 != Y::maximum() {
            let x = if node.line.0 < X::zero() {
                range.end - X::one()
            } else {
                range.start
            };
            *best = (*best).min(node.line.evaluate(x) + delta);
        }
        let m = Self::midpoint(l, r);
        let delta = delta + node.add;
        if range.start < m {
            self.query(k * 2, l, m, range.start..m.min(range.end), delta, best);
        }
        if m < range.end {
            self.query(k * 2 + 1, m, r, m.max(range.start)..range.end, delta, best);
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct RangeNode<X, Y> {
    line: (X, Y),
    min: Y,
    add: Y,
}

const LEAF_SIZE: usize = 16;

struct IndexedLiChaoTree<'a, X, L>
where
    L: LiChaoLine<X>,
{
    size: usize,
    coordinates: &'a [X],
    lines: Vec<L>,
    values: Vec<L::Output>,
}

impl<X, L> IndexedLiChaoTree<'_, X, L>
where
    X: Copy,
    L: LiChaoLine<X>,
{
    fn new(coordinates: &[X]) -> IndexedLiChaoTree<'_, X, L> {
        let size = coordinates.len() - 1;
        IndexedLiChaoTree {
            size,
            coordinates,
            lines: vec![L::infinity(); size / LEAF_SIZE],
            values: vec![L::Output::maximum(); size],
        }
    }

    fn add_line(&mut self, line: L) {
        self.add_line_at(1, self.size.trailing_zeros() as usize, line);
    }

    fn add_line_at(&mut self, mut index: usize, height: usize, mut line: L) {
        let mut left = (index << height) - self.size;
        let mut right = left + (1 << height);
        let mut values = (
            line.evaluate(self.coordinates[left]),
            line.evaluate(self.coordinates[right]),
        );
        loop {
            if right - left <= LEAF_SIZE {
                self.update_values(left..right, line);
                return;
            }
            let middle = (left + right) / 2;
            match place_line(
                &mut self.lines[index],
                &mut line,
                self.coordinates[left],
                self.coordinates[middle],
                self.coordinates[right],
                values.0,
                values.1,
            ) {
                None => return,
                Some((Branch::Left, left_value, right_value)) => {
                    index *= 2;
                    right = middle;
                    values = (left_value, right_value);
                }
                Some((Branch::Right, left_value, right_value)) => {
                    index = 2 * index + 1;
                    left = middle;
                    values = (left_value, right_value);
                }
            }
        }
    }

    #[inline]
    fn update_values(&mut self, range: Range<usize>, line: L) {
        for (&x, value) in self.coordinates[range.clone()]
            .iter()
            .zip(&mut self.values[range])
        {
            *value = (*value).min(line.evaluate(x));
        }
    }

    fn add_segment(&mut self, range: Range<usize>, line: L) {
        let n = self.size;
        if range.is_empty() {
            return;
        }
        let start = range.start.next_multiple_of(LEAF_SIZE).min(range.end);
        let end = (range.end & !(LEAF_SIZE - 1)).max(start);
        self.update_values(range.start..start, line);
        self.update_values(end..range.end, line);
        if start == end {
            return;
        }
        let mut left = n + start - 1;
        let mut right = n + end;
        let width = (left ^ right).ilog2();
        let mask = (1usize << width) - 1;
        let fixed = left;
        left = !left & mask;
        while left != 0 {
            let height = left.trailing_zeros();
            left &= left - 1;
            self.add_line_at((fixed >> height) ^ 1, height as usize, line);
        }
        let fixed = right;
        right &= mask;
        while right != 0 {
            let height = right.trailing_zeros();
            right &= right - 1;
            self.add_line_at((fixed >> height) ^ 1, height as usize, line);
        }
    }

    fn finish(&mut self) {
        for i in 1..self.lines.len() {
            let h = self.size.ilog2() - i.ilog2();
            let start = (i << h) - self.size;
            let end = start + (1 << h);
            let line = self.lines[i];
            self.update_values(start..end, line);
        }
    }

    fn query_min(&self, index: usize) -> Option<L::Output> {
        let x = self.coordinates[index];
        let infinity = L::infinity().evaluate(x);
        let mut result = self.values[index].min(infinity);
        let mut index = (self.size + index) / (2 * LEAF_SIZE);
        while index != 0 {
            result = result.min(self.lines[index].evaluate(x));
            index >>= 1;
        }
        (result != infinity).then_some(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::{WithEmptySegment, Xorshift};

    #[test]
    fn test_li_chao_tree() {
        let mut rng = Xorshift::default();
        let mut offline = OfflineLiChaoTree::new();
        offline.add_segment(0..1, (1, 2));
        assert_eq!(offline.execute(), []);
        let sizes = [
            1, 2, 3, 15, 16, 17, 31, 32, 33, 63, 64, 65, 127, 128, 129, 255, 256, 257, 1025,
        ];
        for (n, lines_per_query) in sizes
            .into_iter()
            .map(|n| (n, 0))
            .chain([1, 31, 32, 33, 63, 64, 65].map(|n| (n, 1)))
            .chain([(34, 9), (35, 9), (51, 9)])
        {
            let lines_only = lines_per_query != 0;
            for (start, a, b) in [(-n, 20, 100), (i32::MAX - 2 * n, 1_000_000_000, 1 << 62)] {
                let domain = start..start + 2 * n;
                let mut online = LiChaoTree::new(domain.clone());
                let mut offline = OfflineLiChaoTree::with_capacity(1);
                let mut values = vec![None; 2 * n as usize];
                let mut expected = Vec::new();
                if lines_only {
                    for _ in 0..2 {
                        offline.query_min(0);
                        offline.add_line((0, i64::MAX));
                        expected.push(None);
                    }
                }
                let steps = match n {
                    _ if lines_only => (n - 1) * lines_per_query,
                    1..=3 => 16,
                    _ => 4096,
                };
                for i in 0..steps {
                    let (l, r) = rng.random(WithEmptySegment(2 * n as usize));
                    let line = (rng.random(-a..=a), rng.random(-b..=b));
                    let range = if lines_only || i % 16 == 15 {
                        online.add_line(line);
                        offline.add_line(line);
                        domain.clone()
                    } else {
                        let range = start + l as i32..start + r as i32;
                        online.add_segment(range.clone(), line);
                        offline.add_segment(range.clone(), line);
                        range
                    };
                    for x in range {
                        let y = i64::from(line.0) * i64::from(x) + line.1;
                        let value = &mut values[(x - start) as usize];
                        *value = Some(value.unwrap_or(i64::MAX).min(y));
                    }
                    if lines_only && (i + 1) % lines_per_query != 0 {
                        continue;
                    }
                    // Segment ends also fall between the queried coordinates.
                    let x = start + 2 * rng.random(0..n);
                    let value = values[(x - start) as usize];
                    assert_eq!(online.query_min(x), value);
                    assert_eq!(offline.query_min(x), expected.len());
                    expected.push(value);
                }
                if !lines_only {
                    for x in domain.rev().step_by(2) {
                        let value = values[(x - start) as usize];
                        assert_eq!(online.query_min(x), value);
                        offline.query_min(x);
                        expected.push(value);
                    }
                }
                assert_eq!(offline.execute(), expected);
            }
        }
    }

    #[test]
    fn test_range_li_chao_tree() {
        let mut rng = Xorshift::default();
        for (n, start) in [1, 2, 3, 31, 32, 33, 127, 256, 513]
            .into_iter()
            .map(|n| (n, -99))
            .chain([(33, i32::MAX - 33)])
        {
            let mut tree = RangeLiChaoTree::new(start..start + n as i32);
            let mut values = vec![None; n];
            for i in 0..64000 {
                let (l, r) = rng.random(WithEmptySegment(n));
                let (l, r) = if i % 13 == 0 { (0, n) } else { (l, r) };
                let a = rng.random(-100..=100);
                let b = rng.random(-100000..=100000);
                let range = start + l as i32..start + r as i32;
                if i % 7 < 4 {
                    tree.add_constant(range, b);
                    for value in values[l..r].iter_mut().flatten() {
                        *value += b;
                    }
                } else {
                    if l == 0 && r == n {
                        tree.add_line((a, b));
                    } else {
                        tree.add_segment(range, (a, b));
                    }
                    for (j, value) in values[l..r].iter_mut().enumerate() {
                        let y = i64::from(a) * ((j + l) as i64 + i64::from(start)) + b;
                        *value = Some(value.unwrap_or(i64::MAX).min(y));
                    }
                }
                let (l, r) = rng.random(WithEmptySegment(n));
                assert_eq!(
                    tree.query_min(start + l as i32..start + r as i32),
                    values[l..r].iter().flatten().copied().min()
                );
            }
        }
    }
}
