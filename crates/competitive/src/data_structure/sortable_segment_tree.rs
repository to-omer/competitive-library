use super::{BitSet, DaryBitSet, Monoid, RangeBoundsExt, SegmentTree, Unsigned};
use std::{
    fmt::{self, Debug, Formatter},
    ops::{BitXor, RangeBounds, Shr},
};

const BLOCK: usize = 64;
const SPARSE: usize = 64;
const DIRTY: u32 = 1 << 31;

/// Point replacement, range sorting by distinct unsigned keys, and ordered aggregation.
/// Keys must remain distinct and the length must be less than 2^23.
/// For ties, rank (key, unique id) pairs. Descending order reverses the tie order too.
/// For signed keys, rank them or flip the sign bit after casting to the unsigned type.
/// Aggregates are recomputed on demand, so a fold can take linear time after sorting.
pub struct SortableSegmentTree<K, M>
where
    M: Monoid,
{
    starts: DaryBitSet,
    runs: Vec<Run>,
    aggregates: SegmentTree<M>,
    dirty: Vec<bool>,
    pending: Vec<usize>,
    nodes: Vec<Node<K, M::T>>,
    free: Vec<u32>,
    count: usize,
    scanned: usize,
}

impl<K, M> Clone for SortableSegmentTree<K, M>
where
    K: Clone,
    M: Monoid,
{
    fn clone(&self) -> Self {
        Self {
            starts: self.starts.clone(),
            runs: self.runs.clone(),
            aggregates: self.aggregates.clone(),
            dirty: self.dirty.clone(),
            pending: self.pending.clone(),
            nodes: self.nodes.clone(),
            free: self.free.clone(),
            count: self.count,
            scanned: self.scanned,
        }
    }
}

impl<K, M> Debug for SortableSegmentTree<K, M>
where
    K: Debug,
    M: Monoid<T: Debug>,
{
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.debug_struct("SortableSegmentTree")
            .field("runs", &self.runs)
            .field("nodes", &self.nodes)
            .finish()
    }
}

impl<K, M> SortableSegmentTree<K, M>
where
    K: Unsigned + BitXor<Output = K> + Shr<u32, Output = K>,
    M: Monoid,
{
    pub fn from_keys(keys: impl ExactSizeIterator<Item = (K, M::T)>) -> Self {
        let n = keys.len();
        assert!(n < 1 << 23);
        let mut bits = BitSet::new(n);
        bits.fill(true);
        let mut nodes = Vec::with_capacity(2 * n);
        let blocks = n.div_ceil(BLOCK);
        for (key, value) in keys {
            nodes.push(Node::leaf(key, value));
        }
        Self {
            starts: bits.into(),
            runs: (0..n as u32).map(|root| Run::new(root, 1, false)).collect(),
            aggregates: SegmentTree::new(blocks),
            dirty: vec![true; blocks],
            pending: (0..blocks).collect(),
            nodes,
            free: Vec::new(),
            count: n,
            scanned: 0,
        }
    }

    pub fn len(&self) -> usize {
        self.runs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.runs.is_empty()
    }

    pub fn get(&self, index: usize) -> (K, M::T) {
        let start = self.starts.prev_one(index + 1).unwrap();
        let run = self.runs[start];
        let mut k = run.id();
        let mut pos = index - start;
        if run.rev() {
            pos = run.len as usize - 1 - pos;
        }
        while self.nodes[k as usize].level() > 0 {
            let [a, b] = self.nodes[k as usize].child;
            let len = self.nodes[k as usize].left() as usize;
            if pos < len {
                k = a;
            } else {
                pos -= len;
                k = b;
            }
        }
        let leaf = &self.nodes[k as usize];
        (leaf.key, leaf.agg[0].clone())
    }

    pub fn set(&mut self, index: usize, key: K, value: M::T) {
        self.cut(index);
        self.cut(index + 1);
        let k = self.runs[index].id();
        self.mark(index);
        self.nodes[k as usize] = Node::leaf(key, value);
    }

    pub fn sort<R>(&mut self, range: R)
    where
        R: RangeBounds<usize>,
    {
        self.sort_range(range, false);
    }

    pub fn sort_descending<R>(&mut self, range: R)
    where
        R: RangeBounds<usize>,
    {
        self.sort_range(range, true);
    }

    pub fn fold<R>(&mut self, range: R) -> M::T
    where
        R: RangeBounds<usize>,
    {
        let range = range
            .to_range_bounded(0, self.len())
            .expect("invalid range");
        if range.is_empty() {
            return M::unit();
        }
        let l = self.starts.prev_one(range.start + 1).unwrap();
        let r = self.starts.prev_one(range.end).unwrap();
        if l == r {
            return self.fold_run(self.runs[l], range.start - l, range.end - l);
        }
        let left = self.runs[l];
        let len = left.len as usize;
        let mut acc = self.fold_run(left, range.start - l, len);
        // Charge scans against the cost of refreshing dirty blocks, so a
        // large batch of edits does not force either strategy indefinitely.
        if self.count > SPARSE
            && l + len + BLOCK * 2 < r
            && self.scanned + self.count >= self.pending.len() * 4
        {
            self.scanned = 0;
            self.refresh();
            let a = (l + len).next_multiple_of(BLOCK);
            let b = r / BLOCK * BLOCK;
            acc = M::operate(&acc, &self.scan(l + len, a));
            acc = M::operate(&acc, &self.aggregates.fold(a / BLOCK..b / BLOCK));
            acc = M::operate(&acc, &self.scan(self.starts.next_one(b).unwrap(), r));
        } else {
            self.scanned = (self.scanned + self.count).min(self.len());
            acc = M::operate(&acc, &self.scan(l + len, r));
        }
        M::operate(&acc, &self.fold_run(self.runs[r], 0, range.end - r))
    }

    pub fn fold_all(&mut self) -> M::T {
        self.fold(..)
    }

    fn fold_run(&mut self, run: Run, l: usize, r: usize) -> M::T {
        let (l, r) = if run.rev() {
            (run.len - r as u32, run.len - l as u32)
        } else {
            (l as u32, r as u32)
        };
        self.query(run.id(), run.len, l, r, run.rev())
    }

    fn query(&mut self, mut k: u32, mut n: u32, mut l: u32, mut r: u32, rev: bool) -> M::T {
        loop {
            if l == 0 && r == n {
                return self.aggregate(k, rev as usize);
            }
            let node = &self.nodes[k as usize];
            let [a, b] = node.child;
            let m = node.left();
            if r <= m {
                k = a;
                n = m;
            } else if l >= m {
                k = b;
                n -= m;
                l -= m;
                r -= m;
            } else {
                let x = self.query(a, m, l, m, rev);
                let y = self.query(b, n - m, 0, r - m, rev);
                return if rev {
                    M::operate(&y, &x)
                } else {
                    M::operate(&x, &y)
                };
            }
        }
    }

    fn sort_range<R>(&mut self, range: R, rev: bool)
    where
        R: RangeBounds<usize>,
    {
        let range = range
            .to_range_bounded(0, self.len())
            .expect("invalid range");
        if range.len() <= 1 {
            return;
        }
        let l = range.start;
        let prev = self.starts.prev_one(l + 1).unwrap();
        let run = self.runs[prev];
        if run.rev() == rev && prev + run.len as usize >= range.end {
            return;
        }
        self.cut(l);
        self.cut(range.end);
        let mut root = self.runs[l].id();
        let mut leaves = Vec::new();
        let mut len = self.runs[l].len;
        let mut p = l + len as usize;
        while p < range.end {
            let next = self.runs[p].id();
            self.starts.set(p, false);
            self.mark(p);
            self.count -= 1;
            let n = self.runs[p].len;
            p += n as usize;
            if n == 1 && range.len() > 8 {
                leaves.push((self.nodes[next as usize].key, next));
            } else {
                root = self.merge(root, len, next, n);
                len += n;
            }
        }
        if !leaves.is_empty() {
            leaves.sort_unstable_by_key(|x| x.0);
            let sub = self.build(&leaves);
            root = self.merge(root, len, sub, leaves.len() as u32);
        }
        self.write(l, Run::new(root, range.len() as u32, rev));
    }

    // A block owns all runs starting inside it, even those extending past its end.
    fn mark(&mut self, p: usize) {
        let b = p / BLOCK;
        if !self.dirty[b] {
            self.pending.push(b);
            self.dirty[b] = true;
        }
    }

    fn scan(&mut self, mut p: usize, r: usize) -> M::T {
        let mut acc = M::unit();
        while p < r {
            let run = self.runs[p];
            acc = M::operate(&acc, &self.aggregate(run.id(), run.rev() as usize));
            p += run.len as usize;
        }
        acc
    }

    fn refresh(&mut self) {
        while let Some(b) = self.pending.pop() {
            self.dirty[b] = false;
            let v = if let Some(p) = self.starts.next_one(b * BLOCK) {
                self.scan(p, (b * BLOCK + BLOCK).min(self.len()))
            } else {
                M::unit()
            };
            self.aggregates.set(b, v);
        }
    }

    fn write(&mut self, index: usize, run: Run) {
        self.runs[index] = run;
        self.mark(index);
    }

    fn cut(&mut self, index: usize) {
        if index == self.len() || self.starts.get(index) {
            return;
        }
        let start = self.starts.prev_one(index).unwrap();
        let run = self.runs[start];
        let root = run.id();
        let rev = run.rev();
        let len = run.len;
        let pos = if rev {
            len - (index - start) as u32
        } else {
            (index - start) as u32
        };
        let (mut a, mut b) = self.split(root, pos);
        if rev {
            std::mem::swap(&mut a, &mut b);
        }
        self.write(start, Run::new(a, (index - start) as u32, rev));
        self.starts.set(index, true);
        self.count += 1;
        self.write(index, Run::new(b, len - (index - start) as u32, rev));
    }

    fn build(&mut self, a: &[(K, u32)]) -> u32 {
        if a.len() == 1 {
            return a[0].1;
        }
        let bit = (a[0].0 ^ a[a.len() - 1].0).ilog2();
        let k = a.partition_point(|&(x, _)| (x >> bit).as_usize() & 1 == 0);
        let l = self.build(&a[..k]);
        let r = self.build(&a[k..]);
        self.merge(l, k as u32, r, (a.len() - k) as u32)
    }

    fn split(&mut self, k: u32, pos: u32) -> (u32, u32) {
        let node = &self.nodes[k as usize];
        let [a, b] = node.child;
        let len = node.left();
        if pos == len {
            self.free.push(k);
            (a, b)
        } else if pos < len {
            let (x, y) = self.split(a, pos);
            self.nodes[k as usize].detach(0, y, pos);
            (x, k)
        } else {
            let (x, y) = self.split(b, pos - len);
            self.nodes[k as usize].detach(1, x, 0);
            (k, y)
        }
    }

    // A compressed trie branches at the highest differing key bit.
    fn merge(&mut self, mut a: u32, mut n: u32, mut b: u32, mut m: u32) -> u32 {
        if self.nodes[a as usize].level() < self.nodes[b as usize].level() {
            std::mem::swap(&mut a, &mut b);
            std::mem::swap(&mut n, &mut m);
        }
        let x = &self.nodes[a as usize];
        let y = &self.nodes[b as usize];
        let diff = x.key ^ y.key;
        if diff != K::zero() && diff.ilog2() >= x.level() {
            let (child, left) = if x.key < y.key {
                ([a, b], n)
            } else {
                ([b, a], m)
            };
            let node = Node {
                key: x.key,
                child,
                info: (left << 8) | (diff.ilog2() + 1) | DIRTY,
                agg: [M::unit(), M::unit()],
            };
            let k = if let Some(k) = self.free.pop() {
                self.nodes[k as usize] = node;
                k
            } else {
                let k = self.nodes.len() as u32;
                self.nodes.push(node);
                k
            };
            return k;
        }
        if x.level() == y.level() {
            assert!(x.level() != 0, "duplicate key");
            let [l, r] = x.child;
            let [s, t] = y.child;
            self.free.push(b);
            let i = x.left();
            let j = y.left();
            self.nodes[a as usize].grow(j);
            self.nodes[a as usize].child = [self.merge(l, i, s, j), self.merge(r, n - i, t, m - j)];
        } else {
            let side = (y.key >> (x.level() - 1)).as_usize() & 1;
            let prev = x.child[side];
            let count = if side == 0 { x.left() } else { n - x.left() };
            self.nodes[a as usize].grow(if side == 0 { m } else { 0 });
            let child = self.merge(prev, count, b, m);
            self.nodes[a as usize].child[side] = child;
        }
        a
    }

    fn aggregate(&mut self, k: u32, dir: usize) -> M::T {
        self.rebuild(k);
        self.nodes[k as usize].agg[dir].clone()
    }

    fn rebuild(&mut self, k: u32) {
        if self.nodes[k as usize].info & DIRTY != 0 {
            let [a, b] = self.nodes[k as usize].child;
            self.rebuild(a);
            self.rebuild(b);
            self.nodes[k as usize].info &= !DIRTY;
            let [a, b] = [a, b].map(|i| &self.nodes[i as usize]);
            let agg = [
                M::operate(&a.agg[0], &b.agg[0]),
                M::operate(&b.agg[1], &a.agg[1]),
            ];
            self.nodes[k as usize].agg = agg;
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Run {
    root: u32,
    len: u32,
}

impl Run {
    const REVERSED: u32 = 1 << 31;

    fn new(root: u32, len: u32, rev: bool) -> Self {
        Self {
            root: root | if rev { Self::REVERSED } else { 0 },
            len,
        }
    }

    fn id(self) -> u32 {
        self.root & !Self::REVERSED
    }

    fn rev(self) -> bool {
        self.root & Self::REVERSED != 0
    }
}

#[derive(Clone, Debug)]
struct Node<K, V> {
    key: K,
    // High to low: dirty flag, 23-bit left subtree size, branching bit + 1 (zero for leaves).
    info: u32,
    child: [u32; 2],
    agg: [V; 2],
}

impl<K, V> Node<K, V> {
    fn leaf(key: K, value: V) -> Self
    where
        V: Clone,
    {
        Self {
            key,
            info: 0,
            child: [0; 2],
            agg: [value.clone(), value],
        }
    }

    fn level(&self) -> u32 {
        self.info & 255
    }

    fn left(&self) -> u32 {
        (self.info & !DIRTY) >> 8
    }

    fn detach(&mut self, side: usize, child: u32, removed: u32) {
        self.child[side] = child;
        self.info = (self.info - (removed << 8)) | DIRTY;
    }

    fn grow(&mut self, left: u32) {
        self.info = (self.info + (left << 8)) | DIRTY;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        algebra::LinearOperation,
        num::{One, Zero, mint_basic::MInt998244353 as M},
        tools::{WithEmptySegment, Xorshift},
    };
    use std::cmp::Reverse;

    #[test]
    fn test_sort_and_fold() {
        let mut rng = Xorshift::default();
        for n in [
            0usize,
            1,
            2,
            7,
            8,
            9,
            63,
            64,
            65,
            SPARSE + 3 * BLOCK - 2,
            SPARSE + 3 * BLOCK - 1,
            SPARSE + 3 * BLOCK,
            257,
            511,
            512,
            513,
            1025,
            4097,
        ] {
            let mut values: Vec<_> = (0..n)
                .map(|i| {
                    let key = if i == 0 { u64::MAX } else { (i - 1) as u64 };
                    (key, (M::from(i % 5 + 1), M::from(i % 7)))
                })
                .collect();
            rng.shuffle(&mut values);
            let mut seg =
                SortableSegmentTree::<_, LinearOperation<M>>::from_keys(values.iter().copied());
            assert_eq!(seg.len(), n);
            assert_eq!(seg.is_empty(), n == 0);
            for i in 1usize..8192 {
                let (l, r) = rng.random(WithEmptySegment(n));
                // Short sorts among the assignments keep enough runs for the block aggregates.
                let range = if i == 2 {
                    n.saturating_sub(3 * BLOCK)..n
                } else if i % 97 == 0 {
                    0..n
                } else if i % 8 == 0 {
                    l..n.min(l + 256)
                } else {
                    l..r
                };
                match i % 1024 {
                    0 | 901..=940 => {
                        seg.sort_descending(range.clone());
                        values[range].sort_unstable_by_key(|&(k, _)| Reverse(k));
                    }
                    1 | 3..=700 if n > 0 && i % 8 != 0 => {
                        let p = if i == 3 { n - 1 } else { rng.random(0..n) };
                        let key = if i % 3 == 0 {
                            values[p].0
                        } else {
                            ((i + 1) as u64) << 32
                        };
                        let value = (M::from(i % 17), M::from(i % 13));
                        seg.set(p, key, value);
                        values[p] = (key, value);
                    }
                    _ => {
                        seg.sort(range.clone());
                        values[range].sort_unstable_by_key(|&(k, _)| k);
                    }
                }
                if n > 0 {
                    let p = rng.random(0..n);
                    assert_eq!(seg.get(p), values[p]);
                }
                let (l, r) = rng.random(WithEmptySegment(n));
                let range = if i <= 3 || i % 67 == 0 { 0..n } else { l..r };
                let (a, b) = if range == (0..n) {
                    seg.fold_all()
                } else {
                    seg.fold(range.clone())
                };
                for x in [M::zero(), M::one()] {
                    let expected = values[range.clone()]
                        .iter()
                        .fold(x, |x, &(_, (a, b))| a * x + b);
                    assert_eq!(a * x + b, expected);
                }
            }
        }
    }
}
