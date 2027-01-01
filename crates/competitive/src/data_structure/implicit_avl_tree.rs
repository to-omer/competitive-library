use super::{
    LazyMapAct, LazyMapMonoidWithKeyAct, MapAgg, RangeBoundsExt, ReversibleMapMonoid,
    avl_rope::AvlRope,
};
use std::{
    mem::{replace, take},
    ops::RangeBounds,
};

/// A reversible sequence with lazy updates, stored in a relaxed AVL tree of chunks.
/// A range operation or edit costs O(B + log n) for constant-time monoid
/// operations. B must be at least four and `act_agg` must always succeed.
/// Prefer this for large sequences, random edits, boundary searches, or
/// noncommutative products. For sums with exact subtraction, prefer
/// `BlockSequence` unless boundary searches dominate. For nearby edits
/// and splitting use `ImplicitSplayTree`.
pub struct ImplicitAvlTree<L, const B: usize = 128>
where
    L: LazyMapMonoidWithKeyAct,
{
    nodes: Vec<Node<L>>,
    chunks: Vec<Vec<L::Key>>,
    root: u32,
    free: Vec<u32>,
    spare: Vec<Vec<L::Key>>,
    // Indexed by split boundary, then by the sibling's side (left or right).
    paths: [[Vec<(u32, u32)>; 2]; 2],
}

impl<L, const B: usize> Default for ImplicitAvlTree<L, B>
where
    L: LazyMapMonoidWithKeyAct,
{
    fn default() -> Self {
        Self::new()
    }
}

impl<L, const B: usize> FromIterator<L::Key> for ImplicitAvlTree<L, B>
where
    L: LazyMapMonoidWithKeyAct + ReversibleMapMonoid,
{
    fn from_iter<I>(iter: I) -> Self
    where
        I: IntoIterator<Item = L::Key>,
    {
        let mut tree = Self::default();
        tree.extend(iter);
        tree
    }
}

impl<L, const B: usize> Extend<L::Key> for ImplicitAvlTree<L, B>
where
    L: LazyMapMonoidWithKeyAct + ReversibleMapMonoid,
{
    fn extend<I>(&mut self, iter: I)
    where
        I: IntoIterator<Item = L::Key>,
    {
        let mut iter = iter.into_iter();
        let mut trees = Vec::new();
        for count in 1usize.. {
            let chunk: Vec<_> = iter.by_ref().take(Self::INITIAL_CHUNK_LEN).collect();
            if chunk.is_empty() {
                break;
            }
            let id = self.alloc();
            self.chunks[id as usize] = chunk;
            let mut tree = self.pull_leaf(id);
            // Each set bit of count represents a run of consecutive chunks.
            for _ in 0..count.trailing_zeros() {
                tree = self.concat(trees.pop().unwrap(), tree);
            }
            trees.push(tree);
        }
        let mut tail = 0;
        while let Some(tree) = trees.pop() {
            tail = self.concat(tree, tail);
        }
        self.root = self.concat(self.root, tail);
    }
}

impl<L, const B: usize> ImplicitAvlTree<L, B>
where
    L: LazyMapMonoidWithKeyAct,
{
    pub fn new() -> Self {
        Self::with_capacity(0)
    }

    /// Reserves the tree nodes for `capacity` elements built by `extend`.
    /// The chunks themselves are allocated as elements are inserted.
    pub fn with_capacity(capacity: usize) -> Self {
        assert!(B >= 4);
        // One branch per pair of joined trees, plus the empty sentinel.
        let slots = capacity
            .div_ceil(Self::INITIAL_CHUNK_LEN)
            .saturating_mul(2)
            .max(1);
        let mut nodes = Vec::with_capacity(slots);
        let mut chunks = Vec::with_capacity(slots);
        nodes.push(Node::empty());
        chunks.push(Vec::new());
        Self {
            nodes,
            chunks,
            root: 0,
            free: Vec::new(),
            spare: Vec::new(),
            paths: Default::default(),
        }
    }

    pub fn len(&self) -> usize {
        self.size(self.root)
    }

    pub fn is_empty(&self) -> bool {
        self.root == 0
    }

    pub fn clear(&mut self) {
        *self = Self::new();
    }

    const INITIAL_CHUNK_LEN: usize = B.div_ceil(2);

    #[inline]
    fn size(&self, edge: u32) -> usize {
        self.nodes[(edge >> 1) as usize].len
    }
}

impl<L, const B: usize> ImplicitAvlTree<L, B>
where
    L: LazyMapMonoidWithKeyAct + ReversibleMapMonoid,
{
    pub fn get(&mut self, mut index: usize) -> Option<&L::Key> {
        if index >= self.len() {
            return None;
        }
        let mut edge = self.root;
        while self.height(edge) != 0 {
            let [left, right] = self.children(edge);
            let n = self.size(left);
            if index < n {
                edge = left;
            } else {
                index -= n;
                edge = right;
            }
        }
        if edge & 1 != 0 {
            index = self.size(edge) - 1 - index;
        }
        self.materialize(edge & !1);
        Some(&self.chunks[(edge >> 1) as usize][index])
    }

    pub fn modify<F>(&mut self, index: usize, f: F)
    where
        F: FnOnce(&L::Key) -> L::Key,
    {
        assert!(index < self.len());
        self.root = self
            .edit(self.root, index, |chunk, i| chunk[i] = f(&chunk[i]))
            .0;
    }

    pub fn insert(&mut self, index: usize, value: L::Key) {
        assert!(index <= self.len());
        if self.is_empty() {
            let id = self.alloc();
            self.chunks[id as usize].push(value);
            self.root = self.pull_leaf(id);
        } else {
            self.root = self
                .edit(self.root, index, |chunk, i| chunk.insert(i, value))
                .0;
        }
    }

    pub fn remove(&mut self, index: usize) -> Option<L::Key> {
        if index >= self.len() {
            return None;
        }
        let (root, value) = self.edit(self.root, index, |chunk, i| chunk.remove(i));
        self.root = root;
        Some(value)
    }

    pub fn push(&mut self, value: L::Key) {
        self.insert(self.len(), value);
    }

    pub fn pop(&mut self) -> Option<L::Key> {
        self.remove(self.len().checked_sub(1)?)
    }

    /// Materializes pending updates before borrowing the elements.
    pub fn iter(&mut self) -> impl DoubleEndedIterator<Item = &L::Key> {
        let mut leaves = Vec::with_capacity((self.nodes.len() - self.free.len()) / 2);
        if !self.is_empty() {
            self.collect_leaves(self.root, &mut leaves);
        }
        let chunks = &self.chunks;
        leaves.into_iter().flat_map(move |edge| {
            let chunk = &chunks[(edge >> 1) as usize];
            (0..chunk.len()).map(move |i| {
                &chunk[if edge & 1 == 0 {
                    i
                } else {
                    chunk.len() - 1 - i
                }]
            })
        })
    }

    pub fn reverse<R>(&mut self, range: R)
    where
        R: RangeBounds<usize>,
    {
        let range = range
            .to_range_bounded(0, self.len())
            .expect("invalid range");
        if range.len() > 1 {
            self.root = self.reverse_range(self.root, range.start, range.end);
        }
    }

    pub fn fold<R>(&mut self, range: R) -> MapAgg<L>
    where
        R: RangeBounds<usize>,
    {
        let range = range
            .to_range_bounded(0, self.len())
            .expect("invalid range");
        if range.is_empty() {
            L::agg_unit()
        } else {
            self.fold_range(self.root, range.start, range.end)
        }
    }

    pub fn update<R>(&mut self, range: R, act: LazyMapAct<L>)
    where
        R: RangeBounds<usize>,
    {
        let range = range
            .to_range_bounded(0, self.len())
            .expect("invalid range");
        if !range.is_empty() {
            self.apply_range(self.root, range.start, range.end, &act, &L::act_unit());
        }
    }

    pub fn partition_point_acc<F>(&mut self, left: usize, mut pred: F) -> usize
    where
        F: FnMut(&MapAgg<L>) -> bool,
    {
        self.find_boundary(self.root, left, false, &mut L::agg_unit(), &mut pred)
            .unwrap_or(self.len())
    }

    pub fn rpartition_point_acc<F>(&mut self, right: usize, mut pred: F) -> usize
    where
        F: FnMut(&MapAgg<L>) -> bool,
    {
        let n = self.len();
        let skip = n.saturating_sub(right);
        n - self
            .find_boundary(self.root ^ 1, skip, true, &mut L::agg_unit(), &mut pred)
            .unwrap_or(n)
    }

    pub fn rotate_left(&mut self, mid: usize) {
        assert!(mid <= self.len());
        if mid == 0 || mid == self.len() {
            return;
        }
        self.reverse(..mid);
        self.reverse(mid..);
        self.root ^= 1;
    }

    pub fn rotate_right(&mut self, k: usize) {
        assert!(k <= self.len());
        self.rotate_left(self.len() - k);
    }

    /// Exchanges two adjacent slices, preserving their internal order.
    pub fn swap_adjacent(&mut self, left: usize, mid: usize, right: usize) {
        assert!(left <= mid && mid <= right && right <= self.len());
        if left != mid && mid != right {
            self.reverse(left..mid);
            self.reverse(mid..right);
            self.reverse(left..right);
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

    fn alloc(&mut self) -> u32 {
        self.free.pop().unwrap_or_else(|| {
            let index = self.nodes.len();
            assert!(index <= (u32::MAX >> 1) as usize, "too many chunks");
            self.nodes.push(Node::empty());
            self.chunks.push(Vec::new());
            index as u32
        })
    }

    #[inline]
    fn agg(&self, edge: u32) -> MapAgg<L> {
        let mut agg = self.nodes[(edge >> 1) as usize].agg.clone();
        if edge & 1 != 0 {
            L::toggle(&mut agg);
        }
        agg
    }

    #[inline]
    fn apply(&mut self, edge: u32, act: &LazyMapAct<L>) {
        let node = &mut self.nodes[(edge >> 1) as usize];
        node.agg = L::act_agg(&node.agg, act).unwrap();
        node.act = L::act_operate(&node.act, act);
    }

    #[inline]
    fn materialize(&mut self, edge: u32) {
        let id = (edge >> 1) as usize;
        let node = &mut self.nodes[id];
        let chunk = &mut self.chunks[id];
        if edge & 1 != 0 {
            chunk.reverse();
        }
        if !L::is_act_unit(&node.act) {
            for x in chunk {
                *x = L::act_key(x, &node.act);
            }
            node.act = L::act_unit();
        }
    }

    fn collect_leaves(&mut self, edge: u32, leaves: &mut Vec<u32>) {
        if self.height(edge) == 0 {
            self.materialize(edge & !1);
            leaves.push(edge);
        } else {
            for child in self.children(edge) {
                self.collect_leaves(child, leaves);
            }
        }
    }

    fn pull_leaf(&mut self, id: u32) -> u32 {
        let node = &mut self.nodes[id as usize];
        let chunk = &self.chunks[id as usize];
        node.height = 0;
        node.len = chunk.len();
        node.agg = L::agg_slice(chunk);
        id * 2
    }

    fn split_leaf(&mut self, id: u32) -> u32 {
        let other = self.alloc();
        let [left, right] = self
            .chunks
            .get_disjoint_mut([id as usize, other as usize])
            .unwrap();
        *right = self.spare.pop().unwrap_or_else(|| Vec::with_capacity(B));
        right.extend(left.drain(left.len() / 2..));
        let left = self.pull_leaf(id);
        let right = self.pull_leaf(other);
        let parent = self.alloc();
        self.branch(parent, left, right)
    }

    fn concat(&mut self, left: u32, right: u32) -> u32 {
        if left == 0 || right == 0 {
            return left | right;
        }
        let id = self.alloc();
        self.link(id, left, right)
    }

    #[inline]
    fn link(&mut self, id: u32, left: u32, right: u32) -> u32 {
        if left == 0 || right == 0 {
            self.free.push(id);
            return left | right;
        }
        if self.size(left) < B / 4 || self.size(right) < B / 4 {
            return self.repair(id, left, right);
        }
        self.join(id, left, right)
    }

    // Only an entire tree can be smaller than a quarter chunk.
    fn repair(&mut self, id: u32, left: u32, right: u32) -> u32 {
        if self.height(left) > 0 {
            let [a, b] = self.children(left);
            let tail = self.link(id, b, right);
            return self.balance(left >> 1, a, tail);
        }
        if self.height(right) > 0 {
            let [a, b] = self.children(right);
            let head = self.link(id, left, a);
            return self.balance(right >> 1, head, b);
        }
        self.materialize(left);
        self.materialize(right);
        let (l, r) = (left >> 1, right >> 1);
        let [a, b] = self
            .chunks
            .get_disjoint_mut([l as usize, r as usize])
            .unwrap();
        a.append(b);
        if a.len() <= B {
            self.spare.push(take(b));
            self.free.push(id);
            self.free.push(r);
            return self.pull_leaf(l);
        }
        b.extend(a.drain(a.len() / 2..));
        let left = self.pull_leaf(l);
        let right = self.pull_leaf(r);
        self.branch(id, left, right)
    }

    fn edit<F, T>(&mut self, edge: u32, i: usize, edit: F) -> (u32, T)
    where
        F: FnOnce(&mut Vec<L::Key>, usize) -> T,
    {
        let id = edge >> 1;
        if self.height(edge) == 0 {
            self.materialize(edge);
            let chunk = &mut self.chunks[id as usize];
            let result = edit(chunk, i);
            let root = if chunk.is_empty() {
                self.free.push(id);
                0
            } else if chunk.len() > B {
                self.split_leaf(id)
            } else {
                self.pull_leaf(id)
            };
            return (root, result);
        }
        let [left, right] = self.children(edge);
        let n = self.size(left);
        let height = self.height(if i < n { left } else { right });
        let (left, right, result, child) = if i < n {
            let (child, result) = self.edit(left, i, edit);
            (child, right, result, child)
        } else {
            let (child, result) = self.edit(right, i - n, edit);
            (left, child, result, child)
        };
        let root = if self.size(child) < B / 4 {
            self.link(id, left, right)
        } else if self.height(child) == height {
            self.branch(id, left, right)
        } else {
            self.balance(id, left, right)
        };
        (root, result)
    }

    fn reverse_range(&mut self, edge: u32, l: usize, r: usize) -> u32 {
        if l == 0 && r == self.size(edge) {
            return edge ^ 1;
        }
        let id = edge >> 1;
        if self.height(edge) == 0 {
            self.materialize(edge);
            self.chunks[id as usize][l..r].reverse();
            return self.pull_leaf(id);
        }
        let [left, right] = self.children(edge);
        let n = self.size(left);
        if r <= n {
            let left = self.reverse_range(left, l, r);
            return self.join(id, left, right);
        }
        if l >= n {
            let right = self.reverse_range(right, l - n, r - n);
            return self.join(id, left, right);
        }

        // Walk inward from both ends. With the right half viewed backwards
        // the two boundary fragments are suffixes in the same orientation.
        let (mut a, mut b) = (left, right ^ 1);
        let (mut i, mut j) = (l, self.size(edge) - r);
        // Interleave the two independent chains of child lookups.
        while self.height(a) > 0 && self.height(b) > 0 {
            (a, i) = self.boundary_step(a, i, 0);
            (b, j) = self.boundary_step(b, j, 1);
        }
        let (x, i) = self.boundary(a, i, 0);
        let (y, j) = self.boundary(b, j, 1);
        let [a, b] = self
            .chunks
            .get_disjoint_mut([x as usize, y as usize])
            .unwrap();
        let common = (a.len() - i).min(b.len() - j);
        a[i..i + common].swap_with_slice(&mut b[j..j + common]);
        if a.len() - i > common {
            b.extend(a.drain(i + common..));
        } else {
            a.extend(b.drain(j + common..));
        }
        let (prefix, left_mid) = self.rebuild(0, x);
        let (suffix, right_mid) = self.rebuild(1, y);
        let head = self.link(id, prefix, right_mid);
        let tail = self.concat(suffix, left_mid);
        self.concat(head, tail ^ 1)
    }

    #[inline]
    fn boundary_step(&mut self, edge: u32, index: usize, side: usize) -> (u32, usize) {
        let child = self.children(edge);
        let n = self.size(child[0]);
        let dir = usize::from(index >= n);
        let sibling = dir ^ 1;
        self.paths[side][sibling].push((edge >> 1, child[sibling]));
        (child[dir], if dir == 0 { index } else { index - n })
    }

    fn boundary(&mut self, mut edge: u32, mut index: usize, side: usize) -> (u32, usize) {
        while self.height(edge) > 0 {
            (edge, index) = self.boundary_step(edge, index, side);
        }
        self.materialize(edge);
        (edge >> 1, index)
    }

    fn rebuild(&mut self, side: usize, id: u32) -> (u32, u32) {
        let mut left = if self.chunks[id as usize].len() > B {
            self.split_leaf(id)
        } else {
            self.pull_leaf(id)
        };
        // Only the first join can have an undersized chunk.
        if let Some((parent, sibling)) = self.paths[side][0].pop() {
            left = self.link(parent, sibling, left);
            while let Some((parent, sibling)) = self.paths[side][0].pop() {
                left = self.join(parent, sibling, left);
            }
        }
        let Some((parent, mut right)) = self.paths[side][1].pop() else {
            return (left, 0);
        };
        self.free.push(parent);
        while let Some((parent, sibling)) = self.paths[side][1].pop() {
            right = self.join(parent, right, sibling);
        }
        (left, right)
    }

    fn fold_range(&self, edge: u32, l: usize, r: usize) -> MapAgg<L> {
        if l == 0 && r == self.size(edge) {
            self.agg(edge)
        } else {
            self.fold_partial(edge, l, r)
        }
    }

    fn fold_partial(&self, edge: u32, l: usize, r: usize) -> MapAgg<L> {
        let id = (edge >> 1) as usize;
        let node = &self.nodes[id];
        let (l, r) = if edge & 1 == 0 {
            (l, r)
        } else {
            (node.len - r, node.len - l)
        };
        let mut agg = if node.height == 0 {
            L::agg_slice(&self.chunks[id][l..r])
        } else {
            let [left, right] = node.child;
            let n = self.size(left);
            if r <= n {
                self.fold_range(left, l, r)
            } else if l >= n {
                self.fold_range(right, l - n, r - n)
            } else {
                L::agg_operate(
                    &self.fold_range(left, l, n),
                    &self.fold_range(right, 0, r - n),
                )
            }
        };
        // Apply pending updates to the result without pushing them to either child.
        if !L::is_act_unit(&node.act) {
            agg = L::act_agg(&agg, &node.act).unwrap();
        }
        if edge & 1 != 0 {
            L::toggle(&mut agg);
        }
        agg
    }

    fn find_boundary<F>(
        &mut self,
        edge: u32,
        skip: usize,
        backwards: bool,
        acc: &mut MapAgg<L>,
        pred: &mut F,
    ) -> Option<usize>
    where
        F: FnMut(&MapAgg<L>) -> bool,
    {
        if skip >= self.size(edge) {
            return None;
        }
        // Traversal follows the edge, but the predicate always sees the original order.
        let mut accept = |part: MapAgg<L>| {
            let next = if backwards {
                L::agg_operate(&part, acc)
            } else {
                L::agg_operate(acc, &part)
            };
            if !pred(&next) {
                return false;
            }
            *acc = next;
            true
        };
        if skip == 0 && accept(self.agg(edge ^ u32::from(backwards))) {
            return None;
        }
        if self.height(edge) == 0 {
            self.materialize(edge & !1);
            let chunk = &self.chunks[(edge >> 1) as usize];
            return (skip..chunk.len()).find(|&i| {
                let j = if edge & 1 == 0 {
                    i
                } else {
                    chunk.len() - 1 - i
                };
                !accept(L::single_agg(&chunk[j]))
            });
        }
        let [left, right] = self.children(edge);
        let n = self.size(left);
        if skip < n
            && let Some(i) = self.find_boundary(left, skip, backwards, acc, pred)
        {
            return Some(i);
        }
        self.find_boundary(right, skip.saturating_sub(n), backwards, acc, pred)
            .map(|i| n + i)
    }

    fn apply_range(
        &mut self,
        edge: u32,
        l: usize,
        r: usize,
        act: &LazyMapAct<L>,
        inherited: &LazyMapAct<L>,
    ) {
        let id = (edge >> 1) as usize;
        let node = &mut self.nodes[id];
        // The inherited action covers the whole node, even outside [l, r).
        if l == r {
            if !L::is_act_unit(inherited) {
                self.apply(edge, inherited);
            }
            return;
        }
        if l == 0 && r == node.len {
            self.apply(edge, &L::act_operate(inherited, act));
            return;
        }
        // A partial update replaces the aggregate, so only carry the pending action down.
        let pending = L::act_operate(&node.act, inherited);
        node.act = L::act_unit();
        let (l, r) = if edge & 1 == 0 {
            (l, r)
        } else {
            (node.len - r, node.len - l)
        };
        if node.height == 0 {
            let chunk = &mut self.chunks[id];
            let (prefix, rest) = chunk.split_at_mut(l);
            let (mid, suffix) = rest.split_at_mut(r - l);
            let combined = L::act_operate(&pending, act);
            if !L::is_act_unit(&pending) {
                for x in prefix {
                    *x = L::act_key(x, &pending);
                }
                for x in suffix {
                    *x = L::act_key(x, &pending);
                }
            }
            for x in mid {
                *x = L::act_key(x, &combined);
            }
            node.agg = L::agg_slice(chunk);
        } else {
            let [left, right] = node.child;
            let n = self.size(left);
            self.apply_range(left, l.min(n), r.min(n), act, &pending);
            let (l, r) = (l.saturating_sub(n), r.saturating_sub(n));
            self.apply_range(right, l, r, act, &pending);
            self.nodes[id].agg = L::agg_operate(&self.agg(left), &self.agg(right));
        }
    }
}

impl<L, const B: usize> AvlRope for ImplicitAvlTree<L, B>
where
    L: LazyMapMonoidWithKeyAct + ReversibleMapMonoid,
{
    const BALANCE: u32 = 5;

    #[inline]
    fn height(&self, edge: u32) -> u32 {
        self.nodes[(edge >> 1) as usize].height
    }

    #[inline]
    fn children(&mut self, edge: u32) -> [u32; 2] {
        let node = &mut self.nodes[(edge >> 1) as usize];
        let [left, right] = node.child;
        if !L::is_act_unit(&node.act) {
            let act = replace(&mut node.act, L::act_unit());
            self.apply(left, &act);
            self.apply(right, &act);
        }
        if edge & 1 == 0 {
            [left, right]
        } else {
            [right ^ 1, left ^ 1]
        }
    }

    #[inline]
    fn branch(&mut self, id: u32, left: u32, right: u32) -> u32 {
        self.nodes[id as usize] = Node {
            child: [left, right],
            len: self.size(left) + self.size(right),
            height: 1 + self.height(left).max(self.height(right)),
            act: L::act_unit(),
            agg: L::agg_operate(&self.agg(left), &self.agg(right)),
        };
        id * 2
    }
}

struct Node<L>
where
    L: LazyMapMonoidWithKeyAct,
{
    child: [u32; 2],
    len: usize,
    height: u32,
    act: LazyMapAct<L>,
    agg: MapAgg<L>,
}

impl<L> Node<L>
where
    L: LazyMapMonoidWithKeyAct,
{
    fn empty() -> Self {
        Self {
            child: [0; 2],
            len: 0,
            height: 0,
            act: L::act_unit(),
            agg: L::agg_unit(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::{
        WithEmptySegment, Xorshift,
        testutil::{ConcatUpdate, sequence_cases},
    };

    fn check_tree<const B: usize>(tree: &ImplicitAvlTree<ConcatUpdate, B>, edge: u32) {
        let node = &tree.nodes[(edge >> 1) as usize];
        if node.height == 0 {
            assert!(node.len <= B);
            assert!(node.len >= B / 4 || edge == tree.root);
        } else {
            let [l, r] = node.child;
            let (a, b) = (tree.height(l), tree.height(r));
            assert!(a.abs_diff(b) <= ImplicitAvlTree::<ConcatUpdate, B>::BALANCE);
            assert_eq!(node.height, a.max(b) + 1);
            assert_eq!(node.len, tree.size(l) + tree.size(r));
            check_tree(tree, l);
            check_tree(tree, r);
        }
    }

    #[test]
    fn implicit_avl_tree() {
        let mut input_rng = Xorshift::default();
        let mut rng = Xorshift::default();
        for mut values in sequence_cases(&mut input_rng, -100..=100, 0..=1024) {
            let mut seq: ImplicitAvlTree<ConcatUpdate, 16> = values.iter().copied().collect();
            assert_eq!(seq.remove(values.len()), None);
            seq.reverse(..);
            values.reverse();
            assert!(seq.iter().eq(values.iter()));
            for step in 0..values.len() + 12 {
                let n = values.len();
                let (l, r) = rng.random(WithEmptySegment(n));
                let i = rng.random(0..=n);
                let x = rng.random(-100..=100);
                match if step < 12 { step } else { rng.random(0..12) } {
                    0 => {
                        seq.insert(i, x);
                        values.insert(i, x);
                    }
                    1 if n != 0 => {
                        let i = i.min(n - 1);
                        assert_eq!(seq.remove(i), Some(values.remove(i)));
                    }
                    2 if i < n => {
                        seq.modify(i, |v| v + x);
                        values[i] += x;
                    }
                    3 => {
                        seq.update(l..r, Some(x));
                        values[l..r].fill(x);
                    }
                    4 => assert_eq!(seq.get(i), values.get(i)),
                    5 => assert_eq!(seq.fold(l..r), values[l..r]),
                    6 => {
                        seq.rotate_left(i);
                        values.rotate_left(i);
                    }
                    7 => {
                        seq.rotate_right(i);
                        values.rotate_right(i);
                    }
                    8 => {
                        let target = &values[l..r];
                        assert_eq!(seq.partition_point_acc(l, |v| target.starts_with(v)), r);
                        assert_eq!(seq.rpartition_point_acc(r, |v| target.ends_with(v)), l);
                    }
                    9 => {
                        let m = rng.random(l..=r);
                        seq.swap_adjacent(l, m, r);
                        values[l..r].rotate_left(m - l);
                    }
                    10 => {
                        let to = rng.random(0..=n - (r - l));
                        seq.move_range(l..r, to);
                        let part: Vec<_> = values.drain(l..r).collect();
                        values.splice(to..to, part);
                    }
                    _ => {
                        seq.reverse(l..r);
                        values[l..r].reverse();
                    }
                }
                assert_eq!(seq.fold(..), values);
                check_tree(&seq, seq.root);
                if step % 31 == 0 {
                    assert!(seq.iter().rev().eq(values.iter().rev()));
                }
            }
        }
    }

    #[test]
    fn implicit_avl_tree_ends() {
        let mut seq = ImplicitAvlTree::<ConcatUpdate, 4>::with_capacity(1024);
        let mut values = Vec::new();
        for i in 0..1024 {
            seq.push(i);
            values.push(i);
            seq.reverse(..);
            values.reverse();
        }
        assert_eq!(seq.fold(..), values);
        seq.update(.., Some(-1));
        assert!(seq.iter().eq(std::iter::repeat_n(&-1, values.len())));
        seq.clear();
        assert!(seq.is_empty());
        seq.push(values[0]);
        seq.extend(values[1..].iter().copied());
        while !seq.is_empty() {
            assert_eq!(seq.pop(), values.pop());
            check_tree(&seq, seq.root);
        }
        assert_eq!(seq.pop(), None);
        assert!(values.is_empty());
    }
}
