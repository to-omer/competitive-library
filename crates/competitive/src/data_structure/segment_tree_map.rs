use super::{Monoid, RangeBoundsExt};
use std::{
    fmt::{self, Debug, Formatter},
    ops::RangeBounds,
};

/// Sparse point updates. Space is linear in the number of distinct indices.
/// Node and edge indices must fit in u32.
/// Prefer SegmentTree when the coordinates fit in memory and many points will be touched.
/// Use LazySegmentTreeMap for range updates or non-identity initial intervals.
pub struct SegmentTreeMap<M>
where
    M: Monoid,
{
    n: usize,
    root: Root<M::T>,
}

impl<M> Clone for SegmentTreeMap<M>
where
    M: Monoid,
{
    fn clone(&self) -> Self {
        Self {
            n: self.n,
            root: self.root.clone(),
        }
    }
}

impl<M> Debug for SegmentTreeMap<M>
where
    M: Monoid<T: Debug>,
{
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.debug_struct("SegmentTreeMap")
            .field("n", &self.n)
            .field("root", &self.root)
            .finish()
    }
}

impl<M> SegmentTreeMap<M>
where
    M: Monoid,
{
    pub fn new(n: usize) -> Self {
        Self {
            n,
            root: Root::Leaf(Vec::new()),
        }
    }
    pub fn set(&mut self, k: usize, x: M::T) {
        assert!(k < self.n);
        self.write::<false>(k, x);
    }
    pub fn update(&mut self, k: usize, x: M::T) {
        assert!(k < self.n);
        self.write::<true>(k, x);
    }
    pub fn get(&self, k: usize) -> M::T {
        assert!(k < self.n);
        match &self.root {
            Root::Leaf(entries) => entries
                .binary_search_by_key(&k, |p| p.0)
                .map_or_else(|_| M::unit(), |i| entries[i].1.clone()),
            Root::Radix(tree) => {
                let mut x = &tree[0];
                while x.child != 0 {
                    x = &tree[x.child as usize + usize::from(k >= x.pivot)];
                }
                if x.pivot == k {
                    x.value.clone()
                } else {
                    M::unit()
                }
            }
            Root::Packed(levels) => levels[0][k / B][k % B].clone(),
            Root::Branch(tree) => {
                if tree.hints[(k / 2) & (tree.hints.len() - 1)] == 0 {
                    return M::unit();
                }
                let leaf = tree.leaf(k);
                let i = leaf.lower_bound(k);
                if i < leaf.len && leaf.keys[i] == k {
                    leaf.products[i].clone()
                } else {
                    M::unit()
                }
            }
        }
    }
    pub fn fold<R>(&self, range: R) -> M::T
    where
        R: RangeBounds<usize>,
    {
        let range = range.to_range_bounded(0, self.n).expect("invalid range");
        if range.is_empty() {
            return M::unit();
        }
        if let Root::Radix(nodes) = &self.root {
            let mut x = &nodes[0];
            while x.child != 0 {
                let c = x.child as usize;
                if range.end <= x.pivot {
                    x = &nodes[c];
                } else if range.start >= x.pivot {
                    x = &nodes[c + 1];
                } else {
                    // The two boundary paths can be traversed independently.
                    let mut left = &nodes[c];
                    let mut right = &nodes[c + 1];
                    let mut suffix = M::unit();
                    let mut prefix = M::unit();
                    while left.child != 0 || right.child != 0 {
                        let i = left.child as usize;
                        let j = right.child as usize;
                        if i != 0 {
                            if range.start < left.pivot {
                                suffix = M::operate(&nodes[i + 1].value, &suffix);
                                left = &nodes[i];
                            } else {
                                left = &nodes[i + 1];
                            }
                        }
                        if j != 0 {
                            if right.pivot < range.end {
                                prefix = M::operate(&prefix, &nodes[j].value);
                                right = &nodes[j + 1];
                            } else {
                                right = &nodes[j];
                            }
                        }
                    }
                    if range.start <= left.pivot {
                        suffix = M::operate(&left.value, &suffix);
                    }
                    if right.pivot < range.end {
                        prefix = M::operate(&prefix, &right.value);
                    }
                    return M::operate(&suffix, &prefix);
                }
            }
            return if range.contains(&x.pivot) {
                x.value.clone()
            } else {
                M::unit()
            };
        }
        let mut acc = M::unit();
        // A range no longer than a full leaf spans at most three adjacent leaves.
        if let Root::Branch(tree) = &self.root
            && range.len() <= B
        {
            let mut leaf = tree.leaf(range.start);
            let mut i = leaf.lower_bound(range.start);
            loop {
                for j in i..leaf.len {
                    if leaf.keys[j] >= range.end {
                        return acc;
                    }
                    M::operate_assign(&mut acc, &leaf.products[j]);
                }
                if leaf.next == 0 || leaf.keys[leaf.len - 1] >= range.end - 1 {
                    break;
                }
                leaf = &tree.nodes[leaf.next as usize];
                i = 0;
            }
            return acc;
        }
        self.visit::<false, _>(range.start, range.end, &mut |x| {
            M::operate_assign(&mut acc, x);
            true
        });
        acc
    }
    pub fn fold_all(&self) -> M::T {
        match &self.root {
            Root::Leaf(entries) => entries
                .iter()
                .fold(M::unit(), |acc, x| M::operate(&acc, &x.1)),
            Root::Radix(tree) => tree[0].value.clone(),
            Root::Packed(levels) => Self::product(&levels.last().unwrap()[0]),
            Root::Branch(tree) => Self::product(&tree.nodes[0].products),
        }
    }
    pub fn partition_point_acc<P>(&self, left: usize, mut pred: P) -> usize
    where
        P: FnMut(&M::T) -> bool,
    {
        let mut acc = M::unit();
        self.visit::<false, _>(left, self.n, &mut |x| {
            let next = M::operate(&acc, x);
            if !pred(&next) {
                return false;
            }
            acc = next;
            true
        })
        .unwrap_or(self.n)
    }
    pub fn rpartition_point_acc<P>(&self, right: usize, mut pred: P) -> usize
    where
        P: FnMut(&M::T) -> bool,
    {
        let mut acc = M::unit();
        self.visit::<true, _>(0, right, &mut |x| {
            let next = M::operate(x, &acc);
            if !pred(&next) {
                return false;
            }
            acc = next;
            true
        })
        .map_or(0, |i| i + 1)
    }

    fn write<const UPDATE: bool>(&mut self, k: usize, x: M::T) {
        if let Root::Packed(levels) = &mut self.root {
            let mut k = k;
            let slot = &mut levels[0][k / B][k % B];
            if UPDATE {
                M::operate_assign(slot, &x);
            } else {
                *slot = x;
            }
            for level in 1..levels.len() {
                let product = Self::product(&levels[level - 1][k / B]);
                k /= B;
                levels[level][k / B][k % B] = product;
            }
            return;
        }
        if let Root::Radix(tree) = &mut self.root {
            Self::radix_write::<UPDATE>(tree, 0, k, x);
            return;
        }
        if let Root::Leaf(entries) = &mut self.root {
            match entries.binary_search_by_key(&k, |p| p.0) {
                Ok(i) => {
                    if UPDATE {
                        M::operate_assign(&mut entries[i].1, &x);
                    } else {
                        entries[i].1 = x;
                    }
                    return;
                }
                Err(i) if entries.len() < B => {
                    entries.insert(i, (k, x));
                    return;
                }
                Err(_) => {}
            }
            // For larger products, binary splits avoid recomputing a full block at each level.
            if std::mem::size_of::<M::T>() >= 16 {
                let mut iter = entries.drain(..);
                let (key, value) = iter.next().unwrap();
                let mut nodes = Vec::with_capacity(2 * B + 1);
                nodes.push(Child {
                    pivot: key,
                    child: 0,
                    value,
                });
                for (key, value) in iter {
                    Self::radix_write::<false>(&mut nodes, 0, key, value);
                }
                Self::radix_write::<false>(&mut nodes, 0, k, x);
                self.root = Root::Radix(nodes);
                return;
            }
            let mut leaf = Node::empty(M::unit);
            leaf.len = B;
            for (i, (key, product)) in entries.drain(..).enumerate() {
                leaf.keys[i] = key;
                leaf.products[i] = product;
            }
            self.root = Root::Branch(Box::new(Branches {
                nodes: vec![leaf],
                hints: Vec::new(),
            }));
        }
        let Root::Branch(tree) = &mut self.root else {
            unreachable!()
        };
        let Branches { nodes, hints } = tree.as_mut();
        if nodes[0].len == B {
            let mut root = Node::empty(M::unit);
            root.len = 1;
            root.children[0] = u32::try_from(nodes.len()).unwrap();
            std::mem::swap(&mut root, &mut nodes[0]);
            nodes.push(root);
            Self::split(nodes, hints, 0, 0);
        }
        Self::insert::<UPDATE>(nodes, hints, 0, k, x);
        // After the first split, the root has at least two entries and each
        // other node has at least B/2. Subtracting one entry per edge leaves
        // at least 7 * nodes.len() - 5 keys. The threshold bounds the packed
        // leaf count by ceil(7 * nodes.len() / 2).
        if nodes.len() >= self.n.div_ceil((B / 2 - 1) * (B / 2)) {
            let mut leaves = vec![std::array::from_fn(|_| M::unit()); self.n.div_ceil(B)];
            for node in nodes.iter().filter(|node| node.children[0] == 0) {
                for (&key, x) in node.keys[..node.len].iter().zip(&node.products) {
                    leaves[key / B][key % B] = x.clone();
                }
            }
            let mut levels = vec![leaves];
            while let Some(last) = levels.last()
                && last.len() > 1
            {
                let mut next = vec![std::array::from_fn(|_| M::unit()); last.len().div_ceil(B)];
                for (y, block) in next.as_flattened_mut().iter_mut().zip(last) {
                    *y = Self::product(block);
                }
                levels.push(next);
            }
            self.root = Root::Packed(levels);
        }
    }

    fn product(block: &[M::T; B]) -> M::T {
        block[1..]
            .iter()
            .fold(block[0].clone(), |acc, x| M::operate(&acc, x))
    }

    fn radix_write<const UPDATE: bool>(
        nodes: &mut Vec<Child<M::T>>,
        i: usize,
        k: usize,
        value: M::T,
    ) {
        // An internal pivot p splits a dyadic interval of radius lowbit(p).
        // Compare the shifted xor so even the full usize domain fits.
        let x = &mut nodes[i];
        if x.child == 0 && x.pivot == k {
            if UPDATE {
                M::operate_assign(&mut x.value, &value);
            } else {
                x.value = value;
            }
        } else if x.child != 0 && (x.pivot ^ k) >> 1 < (x.pivot & x.pivot.wrapping_neg()) {
            let c = x.child as usize;
            let next = c + usize::from(k >= x.pivot);
            Self::radix_write::<UPDATE>(nodes, next, k, value);
            nodes[i].value = M::operate(&nodes[c].value, &nodes[c + 1].value);
        } else {
            let bit = 1usize << (k ^ x.pivot).ilog2();
            let pivot = (k & bit.wrapping_neg()) | bit;
            let other = Child {
                pivot: k,
                child: 0,
                value,
            };
            let new = if k < pivot {
                M::operate(&other.value, &x.value)
            } else {
                M::operate(&x.value, &other.value)
            };
            let child = nodes.len().try_into().unwrap();
            let old = std::mem::replace(
                &mut nodes[i],
                Child {
                    pivot,
                    child,
                    value: new,
                },
            );
            nodes.extend(if k < pivot {
                [other, old]
            } else {
                [old, other]
            });
        }
    }

    fn insert<const UPDATE: bool>(
        nodes: &mut Vec<Node<M::T>>,
        hints: &mut Vec<u32>,
        id: usize,
        k: usize,
        x: M::T,
    ) {
        let node = &mut nodes[id];
        let mut i = node.lower_bound(k);
        if node.children[0] == 0 {
            let mask = hints.len() - 1;
            hints[(k / 2) & mask] = id as u32;
            if node.keys[i] != k {
                node.open(i);
                node.keys[i] = k;
                node.products[i] = x;
            } else if UPDATE {
                M::operate_assign(&mut node.products[i], &x);
            } else {
                node.products[i] = x;
            }
            return;
        }
        i = i.min(node.len - 1);
        let mut child = node.children[i] as usize;
        if nodes[child].len == B {
            Self::split(nodes, hints, id, i);
            if k > nodes[id].keys[i] {
                i += 1;
                child = nodes[id].children[i] as usize;
            }
        }
        Self::insert::<UPDATE>(nodes, hints, child, k, x);
        let c = &nodes[child];
        let last = c.keys[c.len - 1];
        let product = Self::product(&c.products);
        nodes[id].keys[i] = last;
        nodes[id].products[i] = product;
    }

    fn split(nodes: &mut Vec<Node<M::T>>, hints: &mut Vec<u32>, id: usize, i: usize) {
        let right_id = u32::try_from(nodes.len()).unwrap();
        let left_id = nodes[id].children[i] as usize;
        let left = &mut nodes[left_id];
        let mut right = Node::empty(M::unit);
        let m = B / 2;
        left.len = m;
        right.len = B - m;
        left.keys[m..].swap_with_slice(&mut right.keys[..B - m]);
        left.products[m..].swap_with_slice(&mut right.products[..B - m]);
        left.children[m..].swap_with_slice(&mut right.children[..B - m]);
        let last = left.keys[m - 1];
        let product = Self::product(&left.products);
        right.next = std::mem::replace(&mut left.next, right_id);
        let node = &mut nodes[id];
        node.open(i + 1);
        node.children[i + 1] = right_id;
        node.keys[i] = last;
        node.keys[i + 1] = right.keys[right.len - 1];
        node.products[i] = product;
        node.products[i + 1] = Self::product(&right.products);
        nodes.push(right);
        if nodes[left_id].children[0] == 0 {
            // Zero rules out both keys of a pair. Collisions only change
            // which leaf to try first, so check its bounds before using it.
            let start = if hints.len() < nodes.len() * (B / 2) {
                hints.clear();
                hints.resize((nodes.len() * (B / 2)).next_power_of_two(), 0);
                1
            } else {
                right_id as usize
            };
            let mask = hints.len() - 1;
            for (id, node) in nodes.iter().enumerate().skip(start) {
                if node.children[0] == 0 {
                    for &key in &node.keys[..node.len] {
                        hints[(key / 2) & mask] = id as u32;
                    }
                }
            }
        }
    }

    fn visit<const REV: bool, F>(&self, from: usize, to: usize, accept: &mut F) -> Option<usize>
    where
        F: FnMut(&M::T) -> bool,
    {
        match &self.root {
            Root::Leaf(entries) => {
                let first = entries.partition_point(|p| p.0 < from);
                let last = entries.partition_point(|p| p.0 < to);
                let mut iter = entries[first..last].iter();
                let mut test = |p: &(usize, M::T)| (!accept(&p.1)).then_some(p.0);
                if REV {
                    iter.rev().find_map(test)
                } else {
                    iter.find_map(&mut test)
                }
            }
            Root::Packed(levels) => {
                let (mut l, mut r) = (from, to);
                while l < r {
                    let end = if REV { r } else { l };
                    let bits = end
                        .trailing_zeros()
                        .min((r - l).ilog2())
                        .min((levels.len() as u32 - 1) * B.ilog2())
                        / B.ilog2()
                        * B.ilog2();
                    let mut level = bits / B.ilog2();
                    let mut pos = (end >> bits) - usize::from(REV);
                    if !accept(&levels[level as usize][pos / B][pos % B]) {
                        loop {
                            if level == 0 {
                                return Some(pos);
                            }
                            level -= 1;
                            pos *= B;
                            let block = &levels[level as usize][pos / B];
                            for j in 0..B {
                                let i = if REV { B - 1 - j } else { j };
                                if !accept(&block[i]) {
                                    pos += i;
                                    break;
                                }
                            }
                        }
                    }
                    if REV {
                        r -= 1 << bits;
                    } else {
                        l += 1 << bits;
                    }
                }
                None
            }
            Root::Radix(tree) => Self::radix_visit::<REV, _>(tree, &tree[0], from, to, accept),
            Root::Branch(tree) => Self::visit_node::<REV, _>(&tree.nodes, 0, 0, from, to, accept),
        }
    }

    fn radix_visit<const REV: bool, F>(
        nodes: &[Child<M::T>],
        x: &Child<M::T>,
        from: usize,
        to: usize,
        accept: &mut F,
    ) -> Option<usize>
    where
        F: FnMut(&M::T) -> bool,
    {
        let p = x.pivot;
        if x.child != 0 {
            let width = p & p.wrapping_neg();
            if from > p + (width - 1) || to <= p - width {
                return None;
            }
            if from <= p - width && to > p + (width - 1) && accept(&x.value) {
                return None;
            }
            let children = &nodes[x.child as usize..];
            for side in [usize::from(REV), usize::from(!REV)] {
                if (if side == 0 { from < p } else { p < to })
                    && let Some(pos) =
                        Self::radix_visit::<REV, _>(nodes, &children[side], from, to, accept)
                {
                    return Some(pos);
                }
            }
        } else if from <= p && p < to && !accept(&x.value) {
            return Some(p);
        }
        None
    }

    fn visit_node<const REV: bool, F>(
        nodes: &[Node<M::T>],
        id: usize,
        l: usize,
        from: usize,
        to: usize,
        accept: &mut F,
    ) -> Option<usize>
    where
        F: FnMut(&M::T) -> bool,
    {
        let node = &nodes[id];
        let first = node.lower_bound(from);
        let last = (node.lower_bound(to) + 1).min(node.len);
        for j in first..last {
            let i = if REV { last - 1 - (j - first) } else { j };
            let key = node.keys[i];
            let child = node.children[i];
            if child == 0 {
                if key < to && !accept(&node.products[i]) {
                    return Some(key);
                }
            } else {
                let start = if i == 0 { l } else { node.keys[i - 1] + 1 };
                if start < to
                    && (from > start || key >= to || !accept(&node.products[i]))
                    && let Some(pos) =
                        Self::visit_node::<REV, _>(nodes, child as usize, start, from, to, accept)
                {
                    return Some(pos);
                }
            }
        }
        None
    }
}

const B: usize = 16;

#[derive(Clone, Debug)]
enum Root<T> {
    Leaf(Vec<(usize, T)>),
    Branch(Box<Branches<T>>),
    Packed(Vec<Vec<[T; B]>>),
    // A radix node consists of two consecutive child edges. Slot zero is the root edge.
    Radix(Vec<Child<T>>),
}

#[derive(Clone, Debug)]
struct Child<T> {
    pivot: usize,
    child: u32,
    value: T,
}

#[derive(Clone, Debug)]
struct Branches<T> {
    nodes: Vec<Node<T>>,
    hints: Vec<u32>,
}

impl<T> Branches<T> {
    fn leaf(&self, k: usize) -> &Node<T> {
        let id = self.hints[(k / 2) & (self.hints.len() - 1)] as usize;
        let node = &self.nodes[id];
        if id != 0 && node.keys[0] <= k && k <= node.keys[node.len - 1] {
            return node;
        }
        let mut node = &self.nodes[0];
        while node.children[0] != 0 {
            let i = node.lower_bound(k).min(node.len - 1);
            node = &self.nodes[node.children[i] as usize];
        }
        node
    }
}

#[derive(Clone, Debug)]
struct Node<T> {
    // Last key and product of each child, or individual keys and values in a leaf.
    keys: [usize; B],
    products: [T; B],
    children: [u32; B],
    len: usize,
    next: u32,
}

impl<T> Node<T> {
    fn empty(unit: impl Fn() -> T) -> Self {
        Self {
            keys: [usize::MAX; B],
            products: std::array::from_fn(|_| unit()),
            children: [0; B],
            len: 0,
            next: 0,
        }
    }
    fn lower_bound(&self, key: usize) -> usize {
        self.keys.iter().map(|&k| usize::from(k < key)).sum()
    }

    fn open(&mut self, i: usize) {
        self.keys[i..=self.len].rotate_right(1);
        self.products[i..=self.len].rotate_right(1);
        self.children[i..=self.len].rotate_right(1);
        self.len += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        algebra::{AdditiveOperation, ConcatenateOperation, LinearOperation, MaxOperation},
        algorithm::SliceBisectExt as _,
        rand,
        tools::{NotEmptySegment as Nes, WithEmptySegment, Xorshift, testutil::sequence_cases},
    };

    use std::num::Wrapping;

    const N: usize = 1_000;
    const Q: usize = 10_000;
    const A: i64 = 1_000_000_000;

    #[test]
    fn test_segment_tree_map() {
        let mut rng = Xorshift::default();
        let mut arr = vec![0; N + 1];
        let mut seg = SegmentTreeMap::<AdditiveOperation<_>>::new(N);
        for (k, v) in rng.random_iter((..N, 1..=A)).take(Q) {
            seg.set(k, v);
            arr[k + 1] = v;
        }
        for i in 0..N {
            arr[i + 1] += arr[i];
        }
        for i in 0..N {
            for j in i + 1..N + 1 {
                assert_eq!(seg.fold(i..j), arr[j] - arr[i]);
            }
        }
        for (left, v) in rng.random_iter((..=N, 1..=A * N as i64)).take(Q) {
            assert_eq!(
                seg.partition_point_acc(left, |&x| x < v),
                arr[left + 1..].position_bisect(|&x| x - arr[left] >= v) + left
            );
        }
        for (right, v) in rng.random_iter((..=N, 1..=A)).take(Q) {
            assert_eq!(
                seg.rpartition_point_acc(right, |&x| x < v),
                arr[..right].rposition_bisect(|&x| arr[right] - x >= v)
            );
        }

        rand!(rng, mut arr: [-A..=A; N]);
        let mut seg = SegmentTreeMap::<MaxOperation<_>>::new(N);
        for (i, a) in arr.iter().cloned().enumerate() {
            seg.set(i, a);
        }
        for (k, v) in rng.random_iter((..N, -A..=A)).take(Q) {
            seg.set(k, v);
            arr[k] = v;
        }
        for (l, r) in rng.random_iter(Nes(N)).take(Q) {
            let res = arr[l..r].iter().max().cloned().unwrap_or_default();
            assert_eq!(seg.fold(l..r), res);
        }
    }

    #[test]
    fn test_segment_tree_map_concat() {
        let mut input_rng = Xorshift::default();
        let mut rng = Xorshift::default();
        for initial in sequence_cases(&mut input_rng, -A..=A, 0..=256) {
            let n = initial.len();
            let mut seg = SegmentTreeMap::<ConcatenateOperation<_>>::new(n);
            assert!(seg.fold(0..n).is_empty());
            assert_eq!(seg.partition_point_acc(0, |agg| agg.is_empty()), n);
            assert_eq!(seg.rpartition_point_acc(n, |agg| agg.is_empty()), 0);
            for (i, &value) in initial.iter().enumerate() {
                assert!(seg.get(i).is_empty());
                seg.set(i, vec![value]);
                assert_eq!(seg.fold(0..n), initial[..=i]);
            }
            let mut arr: Vec<_> = initial.into_iter().map(|value| vec![value]).collect();
            for append in [false, true] {
                if append {
                    for (i, values) in arr.iter_mut().enumerate() {
                        let value = values[0] + 1;
                        seg.update(i, vec![value]);
                        values.push(value);
                        assert_eq!(seg.get(i), *values);
                    }
                }
                for (l, r) in (0..=n)
                    .map(|i| (0, i))
                    .chain((0..=n).map(|i| (i, n)))
                    .chain(rng.random_iter(WithEmptySegment(n)).take(n))
                {
                    let expected: Vec<_> = arr[l..r].iter().flatten().copied().collect();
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
            }
        }
    }

    #[test]
    fn test_sparse_points() {
        let mut tree = SegmentTreeMap::<ConcatenateOperation<usize>>::new(usize::MAX);
        let mut counts = SegmentTreeMap::<AdditiveOperation<usize>>::new(usize::MAX);
        let mut a = std::collections::BTreeMap::<usize, Vec<usize>>::new();
        for i in (0..usize::BITS).flat_map(|b| [1usize << b, usize::MAX - (1usize << b), 0]) {
            tree.update(i, vec![i]);
            a.entry(i).or_default().push(i);
            counts.update(i, 1);
            for (&key, values) in &a {
                assert_eq!(counts.get(key), values.len());
            }
            let end = i.saturating_add(B);
            assert_eq!(
                counts.fold(i..end),
                a.range(i..end).map(|(_, v)| v.len()).sum::<usize>()
            );
            if let Root::Branch(tree) = &counts.root {
                assert!(tree.nodes.len() <= a.len());
            }
            if let Root::Radix(edges) = &tree.root {
                assert_eq!(edges.len(), 2 * a.len() - 1);
            }
            assert_eq!(
                tree.fold_all(),
                a.values().flatten().copied().collect::<Vec<_>>()
            );
            assert_eq!(
                tree.fold(i..),
                a.range(i..)
                    .flat_map(|(_, v)| v.iter().copied())
                    .collect::<Vec<_>>()
            );
            assert_eq!(tree.partition_point_acc(i, Vec::is_empty), i);
            assert_eq!(tree.rpartition_point_acc(i + 1, Vec::is_empty), i + 1);
        }
    }

    #[test]
    fn test_sparse_and_packed_products() {
        let mut rng = Xorshift::default();
        for n in [B, B + 1, B * B, B * B + 1, B * B * B, B * B * B + 1] {
            let mut tree = SegmentTreeMap::<LinearOperation<Wrapping<u32>>>::new(n);
            let mut a = vec![(Wrapping(1), Wrapping(0)); n];
            for i in 0..2 * n {
                let k = if i >= n {
                    rng.random(0..n)
                } else if n > B * B * B {
                    n - 1 - i
                } else {
                    (i / (4 * B) * 17 * (4 * B) + i % (4 * B)) % n
                };
                let x = (Wrapping(rng.rand64() as u32 | 1), Wrapping(i as u32));
                tree.set(k, x);
                a[k] = x;
                assert_eq!(tree.get(k), x);
                match &tree.root {
                    Root::Branch(tree) => assert!(tree.nodes.len() <= i + 1),
                    Root::Packed(levels) => {
                        assert!(levels.iter().map(Vec::len).sum::<usize>() <= i + 1)
                    }
                    _ => {}
                }
                let (l, r) = match i % 5 {
                    0 => (0, n),
                    1 => (k, n.min(k + B)),
                    2 => (k, n.min(k + B + 1)),
                    3 => (n.min(k + B / 2), n.min(k + B / 2 + B)),
                    _ => rng.random(WithEmptySegment(n)),
                };
                let expected = a[l..r]
                    .iter()
                    .fold((Wrapping(1), Wrapping(0)), |(x, y), &(u, v)| {
                        (u * x, u * y + v)
                    });
                assert_eq!(tree.fold(l..r), expected);
                if l == 0 && r == n {
                    assert_eq!(tree.fold_all(), expected);
                }
            }
        }
    }
}
