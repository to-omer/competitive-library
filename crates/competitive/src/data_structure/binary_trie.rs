use super::{AbelianMonoid, EmptyActLazy, LazyMapAct, LazyMapMonoid, MapAgg};
use std::{
    mem::replace,
    ops::{Bound, RangeBounds},
};

const LEAF_BITS: usize = 10;
const LEAF_SIZE: u64 = 1 << LEAF_BITS;
const WORDS: usize = LEAF_SIZE as usize / 64;
const INLINE_BITS: usize = 31;
const INLINE: u32 = 1 << INLINE_BITS;
const BITMAP: u32 = 1 << 30;
// (element count, prefix bits) at each directory expansion.
const GROWTH: [(usize, usize); 6] = [
    (16, 8),
    (128, 12),
    (512, 14),
    (4096, 17),
    (16384, 19),
    (65536, 20),
];

/// A multiset with xor and order statistics. Supply a lazy map monoid for
/// per-key values, ordered range folds and range updates.
pub struct BinaryTrie<M = EmptyActLazy<()>>
where
    M: LazyMapMonoid,
{
    max_key: u64,
    len: usize,
    xor_mask: u64,
    // Stored keys fit covered. The bits above shift index the directory.
    shift: usize,
    growth: usize,
    covered: u64,
    // Empty (0), node index + 1, BITMAP + leaf index, or INLINE | suffix.
    roots: Box<[u32]>,
    levels: Box<[Vec<Block>]>,
    nodes: Vec<Node<MapAgg<M>, LazyMapAct<M>>>,
    leaves: Vec<Leaf>,
    vacant: Vec<usize>,
    free: Vec<u32>,
    pairs: Vec<usize>,
}

impl<M> Clone for BinaryTrie<M>
where
    M: LazyMapMonoid,
{
    fn clone(&self) -> Self {
        Self {
            max_key: self.max_key,
            len: self.len,
            xor_mask: self.xor_mask,
            shift: self.shift,
            growth: self.growth,
            covered: self.covered,
            roots: self.roots.clone(),
            levels: self.levels.clone(),
            nodes: self.nodes.clone(),
            leaves: self.leaves.clone(),
            vacant: self.vacant.clone(),
            free: self.free.clone(),
            pairs: self.pairs.clone(),
        }
    }
}

impl<M> std::fmt::Debug for BinaryTrie<M>
where
    M: LazyMapMonoid,
{
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BinaryTrie")
            .field("bit_len", &self.max_key.count_ones())
            .field("len", &self.len)
            .field("xor_mask", &self.xor_mask)
            .finish_non_exhaustive()
    }
}

impl BinaryTrie {
    /// Inserts one occurrence, including duplicates.
    pub fn insert(&mut self, key: u64) {
        self.insert_with(key, true, |_| {});
    }

    /// Inserts only if absent. Returns true on insertion.
    pub fn insert_unique(&mut self, key: u64) -> bool {
        self.insert_with(key, false, |_| {})
    }
}

impl<M> BinaryTrie<M>
where
    M: LazyMapMonoid,
{
    const KEYS_ONLY: bool = size_of::<(MapAgg<M>, LazyMapAct<M>)>() == 0;

    pub fn new(bit_len: usize) -> Self {
        Self::with_capacity(bit_len, 0)
    }

    /// Reserves tree nodes for `capacity` distinct keys. The prefix table and bitmaps grow independently.
    pub fn with_capacity(bit_len: usize, capacity: usize) -> Self {
        assert!(bit_len <= 64);

        Self {
            max_key: ((1u128 << bit_len) - 1) as u64,
            xor_mask: 0,
            covered: u64::MAX,
            len: 0,
            shift: if Self::KEYS_ONLY { bit_len.min(63) } else { 0 },
            growth: 0,
            roots: Box::new([0]),
            levels: Box::default(),
            nodes: Vec::with_capacity(2 * capacity),
            leaves: Vec::new(),
            vacant: Vec::new(),
            free: Vec::new(),
            pairs: Vec::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn clear(&mut self) {
        self.len = 0;
        self.xor_mask = 0;
        clear_blocks(&mut self.roots, &mut self.levels, 0);
        self.nodes.clear();
        self.leaves.clear();
        self.vacant.clear();
        self.free.clear();
        self.pairs.clear();
    }

    pub fn set(&mut self, key: u64, value: MapAgg<M>) {
        self.modify_or_insert(key, |x| *x = value);
    }

    pub fn modify_or_insert(&mut self, key: u64, f: impl FnOnce(&mut MapAgg<M>)) {
        self.insert_with(key, false, f);
    }

    pub fn get(&mut self, key: u64) -> Option<MapAgg<M>> {
        assert!(key <= self.max_key);
        if Self::KEYS_ONLY {
            return self.contains(key).then(M::agg_unit);
        }
        let key = key ^ self.xor_mask;
        let root = self.roots[self.bucket(key)];
        if root == 0 {
            return None;
        }
        let mut i = root as usize - 1;
        while self.nodes[i].bit != 0 {
            self.push_at(i);
            i = self.nodes[i].child(key);
        }
        (self.nodes[i].key == key).then(|| self.nodes[i].agg.clone())
    }

    /// Removes one occurrence, returning false if the key was absent.
    pub fn remove(&mut self, key: u64) -> bool {
        assert!(key <= self.max_key);
        let key = key ^ self.xor_mask;
        if key > self.covered {
            return false;
        }
        let bucket = self.bucket(key);
        let root = self.roots[bucket];
        if root == 0 {
            return false;
        }
        if root >= INLINE {
            if root != self.inline(key) {
                return false;
            }
            self.roots[bucket] = 0;
        } else if root >= BITMAP {
            let i = (root - BITMAP) as usize;
            let leaf = &mut self.leaves[i];
            if !leaf.remove(key) {
                return false;
            }
            if leaf.len == 0 {
                self.vacant.push(i);
                self.roots[bucket] = 0;
            }
        } else {
            let i = root as usize - 1;
            if !self.remove_at(i, key) {
                return false;
            }
            if self.nodes[i].count == 0 {
                self.roots[bucket] = 0;
                self.free.push(root);
            }
        }
        self.len -= 1;
        let mut empty = self.roots[bucket] == 0;
        let mut i = bucket;
        for level in &mut self.levels {
            let block = &mut level[i >> 6];
            block.count -= 1;
            if empty {
                block.mask ^= 1 << (i & 63);
                empty = block.mask == 0;
            }
            i >>= 6;
        }
        true
    }

    pub fn contains(&self, key: u64) -> bool {
        self.count(key) != 0
    }

    pub fn count(&self, key: u64) -> usize {
        assert!(key <= self.max_key);
        let key = key ^ self.xor_mask;
        if key > self.covered {
            return 0;
        }
        let root = self.roots[self.bucket(key)];
        if root == 0 || root >= INLINE {
            return usize::from(root != 0 && root == self.inline(key));
        }
        if root >= BITMAP {
            return self.leaves[(root - BITMAP) as usize].count(key);
        }
        let mut node = &self.nodes[root as usize - 1];
        while node.bit != 0 {
            node = &self.nodes[node.child(key)];
        }
        if node.left != 0 && node.key ^ key < LEAF_SIZE {
            self.leaves[node.left - 1].count(key)
        } else if node.key == key {
            node.count
        } else {
            0
        }
    }

    pub fn first(&self) -> Option<u64> {
        self.min_xor(0)
    }

    pub fn last(&self) -> Option<u64> {
        self.max_xor(0)
    }

    /// Returns the largest xor of the argument with any key.
    pub fn max_xor(&self, key: u64) -> Option<u64> {
        self.min_xor(key ^ self.max_key).map(|x| x ^ self.max_key)
    }

    /// Returns the smallest xor of the argument with any key.
    pub fn min_xor(&self, key: u64) -> Option<u64> {
        assert!(key <= self.max_key);
        if self.is_empty() {
            return None;
        }
        let key = key ^ self.xor_mask;
        let target = self.bucket(key);
        let mut i = target;
        if self.roots[i] == 0 {
            let mut d = 0;
            let mut word = self.levels[d][i >> 6].mask;
            while word == 0 {
                i >>= 6;
                d += 1;
                word = self.levels[d][i >> 6].mask;
            }
            i = (i & !63) + nearest_bit(word, (i & 63) as u32) as usize;
            for j in (0..d).rev() {
                let word = self.levels[j][i].mask;
                let digit = ((target >> (6 * j)) & 63) as u32;
                i = i * 64 + nearest_bit(word, digit) as usize;
            }
        }
        let root = self.roots[i];
        if root >= INLINE {
            return Some(key ^ self.inline_key(i, root));
        }
        if root >= BITMAP {
            return Some(
                key ^ ((i as u64) << LEAF_BITS
                    | self.leaves[(root - BITMAP) as usize].nearest(key)),
            );
        }
        let mut node = &self.nodes[root as usize - 1];
        while node.bit != 0 {
            node = &self.nodes[node.child(key)];
        }
        let stored = if node.left == 0 {
            node.key
        } else {
            node.key & !(LEAF_SIZE - 1) | self.leaves[node.left - 1].nearest(key)
        };
        Some(stored ^ key)
    }

    /// Counts keys strictly less than the argument, including repetitions.
    pub fn rank(&self, key: u64) -> usize {
        if key > self.max_key {
            assert_eq!(key, self.max_key + 1);
            return self.len;
        }
        let stored = key ^ self.xor_mask;
        if stored > self.covered {
            return if key < self.xor_mask { 0 } else { self.len };
        }
        let index = self.bucket(stored);
        let xor = self.bucket(self.xor_mask);
        let mut rank = 0;
        for h in 0..self.levels.len() {
            let j = index >> (6 * h);
            let mask = (xor >> (6 * h)) & 63;
            for k in 0..((j ^ mask) & 63) {
                rank += self.block_count(h, (j & !63) + (k ^ mask));
            }
        }
        let root = self.roots[index];
        if root == 0 {
            return rank;
        }
        if root >= INLINE {
            return rank + usize::from(self.inline_key(index, root) ^ self.xor_mask < key);
        }
        if root >= BITMAP {
            return rank + self.leaves[(root - BITMAP) as usize].rank(key, self.xor_mask);
        }
        let mut node = &self.nodes[root as usize - 1];
        while node.bit != 0 && (node.key ^ stored) <= (node.bit | (node.bit - 1)) {
            let child = node.child(stored);
            if key & node.bit != 0 {
                rank += self.nodes[node.child(!stored)].count;
            }
            node = &self.nodes[child];
        }
        if node.bit == 0 && node.left != 0 && node.key ^ stored < LEAF_SIZE {
            return rank + self.leaves[node.left - 1].rank(key, self.xor_mask);
        }
        if node.key ^ self.xor_mask < key {
            rank += node.count;
        }
        rank
    }

    pub fn get_at(&self, mut index: usize) -> Option<u64> {
        if index >= self.len {
            return None;
        }
        let xor = self.bucket(self.xor_mask);
        let mut i = 0;
        for h in (0..self.levels.len()).rev() {
            let mask = (xor >> (6 * h)) & 63;
            for j in 0..64 {
                let child = i * 64 + (j ^ mask);
                let count = self.block_count(h, child);
                if index < count {
                    i = child;
                    break;
                }
                index -= count;
            }
        }
        let root = self.roots[i];
        if root >= INLINE {
            return Some(self.inline_key(i, root) ^ self.xor_mask);
        }
        if root >= BITMAP {
            return Some(
                ((i as u64) << LEAF_BITS
                    | self.leaves[(root - BITMAP) as usize].select(index, self.xor_mask))
                    ^ self.xor_mask,
            );
        }
        let mut node = &self.nodes[root as usize - 1];
        while node.bit != 0 {
            let left = &self.nodes[node.child(self.xor_mask)];
            if index < left.count {
                node = left;
            } else {
                index -= left.count;
                node = &self.nodes[node.child(!self.xor_mask)];
            }
        }
        let stored = if node.left == 0 {
            node.key
        } else {
            node.key & !(LEAF_SIZE - 1) | self.leaves[node.left - 1].select(index, self.xor_mask)
        };
        Some(stored ^ self.xor_mask)
    }

    pub fn xor_all(&mut self, mask: u64)
    where
        M::AggMonoid: AbelianMonoid,
    {
        assert!(mask <= self.max_key);
        self.xor_mask ^= mask;
    }

    pub fn update<R>(&mut self, range: R, act: LazyMapAct<M>)
    where
        R: RangeBounds<u64>,
    {
        if let Some(bounds) = self.range_to_bounds(range)
            && !M::is_act_unit(&act)
            && !self.is_empty()
        {
            self.visit(self.roots[0] as usize - 1, bounds, Some(&act));
        }
    }

    pub fn fold<R>(&mut self, range: R) -> MapAgg<M>
    where
        R: RangeBounds<u64>,
    {
        if let Some(bounds) = self.range_to_bounds(range)
            && !self.is_empty()
            && !Self::KEYS_ONLY
        {
            self.visit(self.roots[0] as usize - 1, bounds, None)
        } else {
            M::agg_unit()
        }
    }

    fn bucket(&self, key: u64) -> usize {
        (key >> self.shift) as usize & (self.roots.len() - 1)
    }

    fn inline(&self, key: u64) -> u32 {
        INLINE | (key & ((1 << self.shift) - 1)) as u32
    }

    fn inline_key(&self, i: usize, root: u32) -> u64 {
        ((i as u64) << self.shift) | u64::from(root ^ INLINE)
    }

    fn block_count(&self, h: usize, i: usize) -> usize {
        if h != 0 {
            return self.levels[h - 1][i].count;
        }
        match self.roots[i] {
            0 => 0,
            root if root >= INLINE => 1,
            root if root >= BITMAP => self.leaves[(root - BITMAP) as usize].len,
            root => self.nodes[root as usize - 1].count,
        }
    }

    fn increase(&mut self, mut i: usize, count: usize) {
        for level in &mut self.levels {
            let block = &mut level[i >> 6];
            block.mask |= 1 << (i & 63);
            block.count += count;
            i >>= 6;
        }
    }

    // Split only the compressed edges that cross the new directory boundary.
    fn expand(&mut self, key: u64, bits: usize) {
        let shift = self.shift;
        let width = 64 - (key | self.max_xor(self.xor_mask).unwrap()).leading_zeros() as usize;
        self.covered = ((1u128 << width) - 1) as u64;
        let prefix = width.saturating_sub(LEAF_BITS).min(bits);
        self.shift = width - prefix;
        let (roots, levels) = directory(prefix);
        let old_levels = replace(&mut self.levels, levels);
        let old = replace(&mut self.roots, roots);
        let masks = old_levels.first().into_iter().flatten().map(|b| b.mask);
        for (j, mut mask) in masks.chain((old.len() == 1).then_some(1)).enumerate() {
            while mask != 0 {
                let i = j * 64 + mask.trailing_zeros() as usize;
                mask &= mask - 1;
                let root = old[i];
                if root >= INLINE {
                    let key = ((i as u64) << shift) | u64::from(root - INLINE);
                    let bucket = self.bucket(key);
                    self.roots[bucket] = self.inline(key);
                    self.increase(bucket, 1);
                } else {
                    self.install(root);
                }
            }
        }
    }

    // A new high bit can invalidate the shared prefix once per growth. Restore the full key width.
    fn widen(&mut self) {
        let root = self.collapse(0, self.roots.len());
        let bit_len = self.max_key.count_ones() as usize;
        let prefix = bit_len
            .saturating_sub(LEAF_BITS)
            .min(GROWTH[self.growth - 1].1);
        self.shift = bit_len - prefix;
        self.covered = u64::MAX;
        (self.roots, self.levels) = directory(prefix);
        if let Some(node) = root {
            let i = self.new_root(node);
            self.install(i);
        }
    }

    fn collapse(&mut self, start: usize, len: usize) -> Option<Node<MapAgg<M>, LazyMapAct<M>>> {
        if len == 1 {
            let root = self.roots[start];
            return match root {
                0 => None,
                i if i >= INLINE => Some(Node::leaf(
                    self.inline_key(start, i),
                    M::agg_unit(),
                    M::act_unit(),
                )),
                i if i >= BITMAP => {
                    let mut leaf =
                        Node::leaf((start as u64) << LEAF_BITS, M::agg_unit(), M::act_unit());
                    leaf.left = (i - BITMAP) as usize + 1;
                    leaf.count = self.leaves[leaf.left - 1].len;
                    Some(leaf)
                }
                _ => {
                    self.free.push(root);
                    Some(self.nodes[root as usize - 1].clone())
                }
            };
        }
        let l = self.collapse(start, len / 2);
        let r = self.collapse(start + len / 2, len / 2);
        match (l, r) {
            (Some(a), Some(b)) => {
                let mut node = Node::leaf(a.key, M::agg_unit(), M::act_unit());
                node.bit = (len as u64 / 2) << self.shift;
                node.count = a.count + b.count;
                node.left = self.new_pair([a, b]);
                Some(node)
            }
            (a, b) => a.or(b),
        }
    }

    fn install(&mut self, root: u32) {
        let node = &self.nodes[root as usize - 1];
        if node.bit >> self.shift != 0 {
            let left = node.left as u32 + 1;
            self.free.push(root);
            self.install(left);
            self.install(left + 1);
            return;
        }
        let bucket = self.bucket(node.key);
        let count = node.count;
        self.roots[bucket] =
            if node.bit == 0 && node.left == 0 && count == 1 && self.shift <= INLINE_BITS {
                self.free.push(root);
                self.inline(node.key)
            } else if self.shift == LEAF_BITS && node.left != 0 {
                self.free.push(root);
                BITMAP + node.left as u32 - 1
            } else {
                root
            };
        self.increase(bucket, count);
    }

    fn insert_with(&mut self, key: u64, multi: bool, f: impl FnOnce(&mut MapAgg<M>)) -> bool {
        assert!(key <= self.max_key);
        if Self::KEYS_ONLY && self.len == 0 {
            self.xor_mask = key;
        }
        let key = key ^ self.xor_mask;
        if Self::KEYS_ONLY {
            if key > self.covered {
                self.widen();
            }
            if self.growth < GROWTH.len() && self.len == GROWTH[self.growth].0 {
                let bits = GROWTH[self.growth].1;
                self.growth += 1;
                if self.shift > LEAF_BITS {
                    self.expand(key, bits);
                }
            }
        }
        let bucket = self.bucket(key);
        let root = self.roots[bucket];
        if root == 0 {
            let mut agg = M::agg_unit();
            f(&mut agg);
            self.roots[bucket] = if Self::KEYS_ONLY && self.shift <= INLINE_BITS {
                self.inline(key)
            } else {
                self.new_root(Node::leaf(key, agg, M::act_unit()))
            };
        } else if root >= BITMAP && self.shift <= LEAF_BITS && root != self.inline(key) {
            f(&mut M::agg_unit());
            let id = if root >= INLINE {
                let old = u64::from(root - INLINE);
                let id = self.new_leaf(old, 1);
                self.roots[bucket] = BITMAP + id as u32;
                id
            } else {
                (root - BITMAP) as usize
            };
            if !self.leaves[id].insert(key, multi) {
                return false;
            }
        } else {
            let id = if root >= INLINE {
                if !multi && root == self.inline(key) {
                    f(&mut M::agg_unit());
                    return false;
                }
                let id = self.new_root(Node::leaf(
                    self.inline_key(bucket, root),
                    M::agg_unit(),
                    M::act_unit(),
                ));
                self.roots[bucket] = id;
                id
            } else {
                root
            };
            if !self.insert_at(id as usize - 1, key, multi, f) {
                return false;
            }
        }
        self.len += 1;
        self.increase(bucket, 1);
        true
    }

    fn new_leaf(&mut self, key: u64, count: usize) -> usize {
        let id = self.vacant.pop().unwrap_or_else(|| {
            self.leaves.push(Leaf::default());
            self.leaves.len() - 1
        });
        let leaf = &mut self.leaves[id];
        let j = key as usize >> 6 & (WORDS - 1);
        let mask = 1 << (key & 63);
        leaf.words[j] = mask;
        leaf.len = count;
        let mut extra = count - 1;
        let mut i = 0;
        while extra != 0 {
            if i == leaf.extra.len() {
                leaf.extra.push([0; WORDS]);
            }
            if extra & 1 != 0 {
                leaf.extra[i][j] = mask;
            }
            i += 1;
            extra >>= 1;
        }
        id
    }

    fn new_pair(&mut self, pair: [Node<MapAgg<M>, LazyMapAct<M>>; 2]) -> usize {
        if let Some(i) = self.pairs.pop() {
            [self.nodes[i], self.nodes[i + 1]] = pair;
            i
        } else {
            let i = self.nodes.len();
            self.nodes.extend(pair);
            i
        }
    }

    fn new_root(&mut self, leaf: Node<MapAgg<M>, LazyMapAct<M>>) -> u32 {
        if let Some(id) = self.free.pop() {
            self.nodes[id as usize - 1] = leaf;
            id
        } else {
            self.nodes.push(leaf);
            self.nodes.len() as u32
        }
    }

    fn insert_at(
        &mut self,
        i: usize,
        key: u64,
        multi: bool,
        f: impl FnOnce(&mut MapAgg<M>),
    ) -> bool {
        let node = &mut self.nodes[i];
        let diff = node.key ^ key;
        if Self::KEYS_ONLY && node.bit == 0 && diff < LEAF_SIZE {
            f(&mut node.agg);
            if node.left == 0 {
                if diff == 0 {
                    node.count += usize::from(multi);
                    return multi;
                }
                let (old, count) = (node.key, node.count);
                let id = self.new_leaf(old, count);
                self.nodes[i].left = id + 1;
            }
            let node = &mut self.nodes[i];
            let inserted = self.leaves[node.left - 1].insert(key, multi);
            node.count += usize::from(inserted);
            return inserted;
        }
        if diff > (node.bit | node.bit.saturating_sub(1)) {
            // An earlier differing bit splits this compressed edge.
            let bit = 1 << diff.ilog2();
            let mut agg = M::agg_unit();
            f(&mut agg);
            let leaf = Node::leaf(key, agg, M::act_unit());
            let parent = Node {
                key,
                bit,
                left: 0,
                count: node.count + 1,
                agg: M::agg_unit(),
                lazy: M::act_unit(),
            };
            let old = replace(node, parent);
            let mut pair = [old, leaf];
            if key & bit == 0 {
                pair.swap(0, 1);
            }
            self.nodes[i].left = self.new_pair(pair);
            self.pull(i);
            return true;
        }
        if node.bit == 0 {
            f(&mut node.agg);
            node.count += usize::from(multi);
            return multi;
        }
        let child = node.child(key);
        self.push_at(i);
        let added = self.insert_at(child, key, multi, f);
        self.nodes[i].count += usize::from(added);
        self.pull(i);
        added
    }

    fn remove_at(&mut self, i: usize, key: u64) -> bool {
        let node = &self.nodes[i];
        if node.bit == 0 {
            if node.left != 0 {
                let id = node.left - 1;
                if node.key ^ key >= LEAF_SIZE || !self.leaves[id].remove(key) {
                    return false;
                }
                if node.count == 1 {
                    self.vacant.push(id);
                }
            } else if node.key != key {
                return false;
            }
        } else {
            let child = node.child(key);
            let other = node.child(!key);
            self.push_at(i);
            if !self.remove_at(child, key) {
                return false;
            }
            if self.nodes[child].count == 0 {
                self.pairs.push(self.nodes[i].left);
                self.nodes.swap(i, other);
                return true;
            }
            self.pull(i);
        }
        self.nodes[i].count -= 1;
        true
    }

    fn pull(&mut self, i: usize) {
        let l = self.nodes[i].left;
        self.nodes[i].agg = M::agg_operate(&self.nodes[l].agg, &self.nodes[l + 1].agg);
    }

    fn push_at(&mut self, i: usize) {
        let node = &mut self.nodes[i];
        if !M::is_act_unit(&node.lazy) {
            let act = replace(&mut node.lazy, M::act_unit());
            let l = node.left;
            self.apply_at(l, &act);
            self.apply_at(l + 1, &act);
        }
    }

    fn apply_at(&mut self, i: usize, act: &LazyMapAct<M>) {
        let node = &mut self.nodes[i];
        if let Some(agg) = M::act_agg(&node.agg, act) {
            node.agg = agg;
            if node.bit != 0 {
                M::act_operate_assign(&mut node.lazy, act);
            }
        } else {
            assert_ne!(node.bit, 0, "act failed on leaf");
            let l = node.left;
            self.push_at(i);
            self.apply_at(l, act);
            self.apply_at(l + 1, act);
            self.pull(i);
        }
    }

    fn visit(&mut self, i: usize, bounds: (u64, u64), act: Option<&LazyMapAct<M>>) -> MapAgg<M> {
        let node = &self.nodes[i];
        let mask = node.bit | node.bit.saturating_sub(1);
        let key = node.key ^ self.xor_mask;
        if key & !mask > bounds.1 || key | mask < bounds.0 {
            return M::agg_unit();
        }
        if bounds.0 <= key & !mask && key | mask <= bounds.1 {
            if let Some(act) = act {
                self.apply_at(i, act);
                return M::agg_unit();
            }
            return node.agg.clone();
        }
        let l = node.child(self.xor_mask);
        let r = node.child(!self.xor_mask);
        self.push_at(i);
        let a = self.visit(l, bounds, act);
        let b = self.visit(r, bounds, act);
        if act.is_some() {
            self.pull(i);
            M::agg_unit()
        } else {
            M::agg_operate(&a, &b)
        }
    }

    fn range_to_bounds<R>(&self, range: R) -> Option<(u64, u64)>
    where
        R: RangeBounds<u64>,
    {
        let start = match range.start_bound() {
            Bound::Included(&x) => {
                assert!(x <= self.max_key || (self.max_key < u64::MAX && x == self.max_key + 1));
                if x <= self.max_key { Some(x) } else { None }
            }
            Bound::Excluded(&x) => {
                assert!(x <= self.max_key);
                (x < self.max_key).then(|| x + 1)
            }
            Bound::Unbounded => Some(0),
        };
        let end = match range.end_bound() {
            Bound::Included(&x) => {
                assert!(x <= self.max_key);
                Some(x)
            }
            Bound::Excluded(&x) => {
                if x == 0 {
                    None
                } else {
                    assert!(self.max_key == u64::MAX || x <= self.max_key + 1);
                    Some((x - 1).min(self.max_key))
                }
            }
            Bound::Unbounded => Some(self.max_key),
        };
        if let (Some(start), Some(end)) = (start, end) {
            (start <= end).then_some((start, end))
        } else {
            None
        }
    }
}

fn directory(prefix: usize) -> (Box<[u32]>, Box<[Vec<Block>]>) {
    let mut n = 1usize << prefix;
    let roots = vec![0; n].into_boxed_slice();
    let mut levels = Vec::with_capacity(prefix.div_ceil(6));
    while n > 1 {
        n = n.div_ceil(64);
        levels.push(vec![Block::default(); n]);
    }
    (roots, levels.into_boxed_slice())
}

fn clear_blocks(roots: &mut [u32], levels: &mut [Vec<Block>], i: usize) {
    if let Some((blocks, children)) = levels.split_last_mut() {
        let mut mask = std::mem::take(&mut blocks[i]).mask;
        while mask != 0 {
            clear_blocks(roots, children, i * 64 + mask.trailing_zeros() as usize);
            mask &= mask - 1;
        }
    } else {
        roots[i] = 0;
    }
}

#[derive(Default, Clone)]
struct Leaf {
    words: [u64; WORDS],
    len: usize,
    // Plane i stores bit i of each key's multiplicity beyond its first copy.
    extra: Vec<[u64; WORDS]>,
}

impl Leaf {
    fn insert(&mut self, key: u64, multi: bool) -> bool {
        let w = key as usize >> 6 & (WORDS - 1);
        let mask = 1 << (key & 63);
        if self.words[w] & mask != 0 {
            if !multi {
                return false;
            }
            let mut i = 0;
            while i < self.extra.len() && self.extra[i][w] & mask != 0 {
                self.extra[i][w] ^= mask;
                i += 1;
            }
            if i == self.extra.len() {
                self.extra.reserve_exact(1);
                self.extra.push([0; WORDS]);
            }
            self.extra[i][w] |= mask;
        } else {
            self.words[w] |= mask;
        }
        self.len += 1;
        true
    }

    fn remove(&mut self, key: u64) -> bool {
        let w = key as usize >> 6 & (WORDS - 1);
        let mask = 1 << (key & 63);
        if self.words[w] & mask == 0 {
            return false;
        }
        if let Some(i) = self.extra.iter().position(|p| p[w] & mask != 0) {
            for plane in &mut self.extra[..=i] {
                plane[w] ^= mask;
            }
        } else {
            self.words[w] ^= mask;
        }
        self.len -= 1;
        true
    }

    fn count(&self, key: u64) -> usize {
        let w = key as usize >> 6 & (WORDS - 1);
        let bit = |p: &[u64; WORDS]| (p[w] >> (key & 63) & 1) as usize;
        bit(&self.words)
            + self
                .extra
                .iter()
                .enumerate()
                .map(|(i, p)| bit(p) << i)
                .sum::<usize>()
    }

    fn nearest(&self, key: u64) -> u64 {
        for offset in 0..WORDS {
            let w = offset ^ ((key as usize >> 6) & (WORDS - 1));
            if self.words[w] != 0 {
                return (w as u64) << 6 | u64::from(nearest_bit(self.words[w], key as u32 & 63));
            }
        }
        unreachable!()
    }

    fn rank(&self, key: u64, xor: u64) -> usize {
        let digit = key as usize >> 6 & (WORDS - 1);
        let mask = xor as usize >> 6 & (WORDS - 1);
        let mut low = 0;
        for k in 0..(key & 63) {
            low |= 1 << (k ^ (xor & 63));
        }
        let prefix = |p: &[u64; WORDS]| {
            (0..digit)
                .map(|w| p[w ^ mask].count_ones() as usize)
                .sum::<usize>()
                + (p[digit ^ mask] & low).count_ones() as usize
        };
        prefix(&self.words)
            + self
                .extra
                .iter()
                .enumerate()
                .map(|(i, p)| prefix(p) << i)
                .sum::<usize>()
    }

    fn select(&self, mut index: usize, xor: u64) -> u64 {
        let mut counts = self.words.map(|x| x.count_ones() as usize);
        for (i, plane) in self.extra.iter().enumerate() {
            for (count, x) in counts.iter_mut().zip(plane) {
                *count += (x.count_ones() as usize) << i;
            }
        }
        for w in 0..WORDS {
            let j = w ^ (xor as usize >> 6 & (WORDS - 1));
            if index < counts[j] {
                for b in 0..64 {
                    let bit = b ^ (xor & 63);
                    if self.words[j] >> bit & 1 != 0 {
                        let k = (j as u64) << 6 | bit;
                        let c = self.count(k);
                        if index < c {
                            return k;
                        }
                        index -= c;
                    }
                }
            }
            index -= counts[j];
        }
        unreachable!()
    }
}

#[derive(Default, Clone, Copy)]
struct Block {
    mask: u64,
    count: usize,
}

#[derive(Clone)]
struct Node<V, A> {
    key: u64,
    bit: u64,
    // Child pair for branches, one-based bitmap index for grouped leaves.
    left: usize,
    count: usize,
    agg: V,
    lazy: A,
}

impl<V, A> Node<V, A> {
    fn leaf(key: u64, agg: V, lazy: A) -> Self {
        Self {
            key,
            bit: 0,
            left: 0,
            count: 1,
            agg,
            lazy,
        }
    }

    fn child(&self, key: u64) -> usize {
        self.left + usize::from(key & self.bit != 0)
    }
}

fn nearest_bit(mut word: u64, digit: u32) -> u32 {
    if word.is_power_of_two() {
        return word.trailing_zeros();
    }
    let masks = [
        0xaaaa_aaaa_aaaa_aaaa,
        0xcccc_cccc_cccc_cccc,
        0xf0f0_f0f0_f0f0_f0f0,
        0xff00_ff00_ff00_ff00,
        0xffff_0000_ffff_0000,
        0xffff_ffff_0000_0000,
    ];
    for (bit, mask) in masks.into_iter().enumerate().rev() {
        let matching = word & if digit >> bit & 1 == 1 { mask } else { !mask };
        if matching != 0 {
            word = matching;
        }
    }
    word.trailing_zeros()
}

#[cfg(kani)]
mod verification {
    use super::*;
    use crate::algebra::RangeSumRangeAdd;

    #[kani::proof]
    fn proof_range_bounds() {
        let bit_len: usize = kani::any();
        let lo: u64 = kani::any();
        let hi: u64 = kani::any();
        let lower_kind: u8 = kani::any();
        let upper_kind: u8 = kani::any();
        kani::assume(bit_len <= 64 && lower_kind < 3 && upper_kind < 3);
        let limit = 1u128 << bit_len;
        let lower = match lower_kind {
            0 => {
                kani::assume(lo as u128 <= limit);
                Bound::Included(lo)
            }
            1 => {
                kani::assume((lo as u128) < limit);
                Bound::Excluded(lo)
            }
            _ => Bound::Unbounded,
        };
        let upper = match upper_kind {
            0 => {
                kani::assume((hi as u128) < limit);
                Bound::Included(hi)
            }
            1 => {
                kani::assume(hi as u128 <= limit);
                Bound::Excluded(hi)
            }
            _ => Bound::Unbounded,
        };
        let range = (lower, upper);
        let trie = BinaryTrie::<RangeSumRangeAdd<i64>>::new(bit_len);
        let normalized = trie.range_to_bounds(range);
        if let Some((l, r)) = normalized {
            kani::assert(
                l <= r && (r as u128) < limit,
                "For every binary-trie key width from 0 through 64 and all valid u64 bounds, a normalized nonempty range stays within the key universe",
            );
        }
        let key: u64 = kani::any();
        kani::assert(
            normalized.is_some_and(|(l, r)| l <= key && key <= r)
                == ((key as u128) < limit && range.contains(&key)),
            "Binary-trie range normalization preserves membership for every u64 key, including included, excluded, unbounded, reversed, and empty ranges",
        );
        kani::cover!(bit_len == 64 && lower_kind == 1 && lo == u64::MAX);
        kani::cover!(bit_len == 0 && normalized == Some((0, 0)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        algebra::RangeSumRangeAdd,
        tools::{Xorshift, testutil::DescendAffine},
    };
    use std::{
        collections::{BTreeMap, BTreeSet},
        ops::{Bound, RangeBounds},
    };

    #[test]
    fn test_binary_trie_range_sum() {
        const A: i64 = 100;
        const Q: usize = 4_000;
        let mut rng = Xorshift::default();

        for bit_len in [0, 1, 6, 64] {
            let mut trie = BinaryTrie::<RangeSumRangeAdd<i64>>::new(bit_len);
            let mut map = BTreeMap::new();
            let universe = (bit_len < 64).then(|| 1u64 << bit_len);
            let max_key = universe.map_or(u64::MAX, |n| n - 1);

            for _ in 0..Q {
                let key = match universe {
                    Some(n) => rng.random(0..n),
                    None => rng.random(..),
                };
                let mut x = match universe {
                    Some(_) => rng.random(0..=max_key),
                    None => rng.random(..),
                };
                let mut y = match universe {
                    Some(_) => rng.random(0..=max_key),
                    None => rng.random(..),
                };
                if x > y {
                    std::mem::swap(&mut x, &mut y);
                }
                let range = (
                    match rng.random(0..3) {
                        0 => Bound::Excluded(x),
                        1 => Bound::Included(x),
                        _ => Bound::Unbounded,
                    },
                    match rng.random(0..3) {
                        0 => Bound::Excluded(y),
                        1 => Bound::Included(y),
                        _ => Bound::Unbounded,
                    },
                );
                match rng.random(0..11) {
                    10 => assert_eq!(trie.remove(key), map.remove(&key).is_some()),
                    0 => {
                        let value = (rng.random(-A..=A), rng.random(0i64..=5));
                        trie.set(key, value);
                        map.insert(key, value);
                    }
                    1 => {
                        let dx = rng.random(-A..=A);
                        let dy = rng.random(0i64..=3);
                        trie.modify_or_insert(key, |value| {
                            value.0 += dx;
                            value.1 += dy;
                        });
                        let value = map.entry(key).or_insert((0, 0));
                        value.0 += dx;
                        value.1 += dy;
                    }
                    2 => {
                        assert_eq!(trie.get(key), map.get(&key).copied());
                        assert_eq!(trie.rank(key), map.range(..key).count());
                    }
                    3 => {
                        let add = rng.random(-A..=A);
                        trie.update(range, add);
                        for (key, value) in map.iter_mut() {
                            if range.contains(key) {
                                value.0 += add * value.1;
                            }
                        }
                    }
                    4 => {
                        assert_eq!(
                            trie.fold(range),
                            map.iter()
                                .filter(|(key, _)| range.contains(key))
                                .fold((0, 0), |(sx, sy), (_, &(x, y))| (sx + x, sy + y))
                        );
                    }
                    5 => {
                        let add = rng.random(-A..=A);
                        trie.update(.., add);
                        for value in map.values_mut() {
                            value.0 += add * value.1;
                        }
                    }
                    6 => {
                        assert_eq!(
                            trie.fold(..),
                            map.values()
                                .fold((0, 0), |(sx, sy), &(x, y)| (sx + x, sy + y))
                        );
                    }
                    7 => {
                        let add = rng.random(-A..=A);
                        trie.update(..=max_key, add);
                        for value in map.values_mut() {
                            value.0 += add * value.1;
                        }
                    }
                    8 => {
                        assert_eq!(
                            trie.fold(max_key..=max_key),
                            map.get(&max_key).copied().unwrap_or((0, 0))
                        );
                    }
                    _ => {
                        let mask = match universe {
                            Some(n) => rng.random(0..n),
                            None => rng.random(..),
                        };
                        trie.xor_all(mask);
                        map = map
                            .into_iter()
                            .map(|(key, value)| (key ^ mask, value))
                            .collect();
                    }
                }
                assert_eq!(trie.len(), map.len());
                assert_eq!(trie.is_empty(), map.is_empty());
            }

            trie.clear();
            map.clear();
            assert_eq!(trie.fold(..), (0, 0));
            assert!(trie.is_empty());
        }
    }

    #[test]
    fn test_binary_trie_non_commutative_descending_lazy() {
        const B: usize = 5;
        const Q: usize = 2_000;
        let mut rng = Xorshift::default();
        let mut trie = BinaryTrie::<DescendAffine>::new(B);
        let mut map = BTreeMap::<u64, Vec<i64>>::new();
        let universe = 1u64 << B;

        for _ in 0..Q {
            let key = rng.random(0..universe);
            let l = rng.random(0..=universe);
            let r = rng.random(l..=universe);
            match rng.random(0..5) {
                0 => {
                    let value = vec![rng.random(-100..=100)];
                    trie.set(key, value.clone());
                    map.insert(key, value);
                }
                1 => {
                    let value = rng.random(-100..=100);
                    trie.modify_or_insert(key, |bucket| {
                        if bucket.is_empty() {
                            bucket.push(value);
                        } else {
                            bucket[0] += value;
                        }
                    });
                    map.entry(key)
                        .and_modify(|bucket| bucket[0] += value)
                        .or_insert_with(|| vec![value]);
                }
                2 => {
                    let act = (rng.random(-1..=1), rng.random(-100..=100));
                    trie.update(l..r, act);
                    for (_, bucket) in map.range_mut(l..r) {
                        for value in bucket {
                            *value = act.0 * *value + act.1;
                        }
                    }
                }
                3 => {
                    assert_eq!(trie.get(key), map.get(&key).cloned());
                }
                _ => {
                    let expected = map
                        .range(l..r)
                        .flat_map(|(_, value)| value.iter().copied())
                        .collect::<Vec<_>>();
                    assert_eq!(trie.fold(l..r), expected);
                }
            }
            assert_eq!(trie.len(), map.len());
        }
    }

    #[test]
    fn test_binary_trie_multiset() {
        let mut rng = Xorshift::default();
        for bits in [
            0, 1, 2, 6, 10, 11, 16, 30, 31, 32, 47, 48, 50, 51, 52, 63, 64,
        ] {
            let max = ((1u128 << bits) - 1) as u64;
            let mut trie = BinaryTrie::with_capacity(bits, 64);
            let mut values = Vec::new();
            for i in 0..2048 {
                let key = match i % 8 {
                    _ if i % 256 == 1 => 1 & max,
                    0 | 1 => 0,
                    2 | 3 => max,
                    _ => rng.rand64() & max,
                };
                let op = match i % 256 {
                    0..=31 => 0,
                    32..=63 => 1,
                    64..=71 => 2,
                    255 => 3,
                    _ => rng.random(0..3),
                };
                match op {
                    0 => {
                        if i % 256 <= 1 || i % 8 >= 6 {
                            let fresh = !values.contains(&key);
                            assert_eq!(trie.insert_unique(key), fresh);
                            if !fresh {
                                continue;
                            }
                        } else {
                            trie.insert(key);
                        }
                        values.push(key);
                    }
                    1 => {
                        let x = if i % 2 == 0 && !values.is_empty() {
                            values[rng.random(0..values.len())]
                        } else {
                            key
                        };
                        let index = values.iter().position(|&v| v == x);
                        assert_eq!(trie.remove(x), index.is_some());
                        if let Some(j) = index {
                            values.swap_remove(j);
                        }
                    }
                    2 => {
                        trie.xor_all(key);
                        for x in &mut values {
                            *x ^= key;
                        }
                    }
                    _ => {
                        trie.clear();
                        values.clear();
                    }
                }
                values.sort_unstable();
                assert_eq!(trie.len(), values.len());
                assert_eq!(trie.is_empty(), values.is_empty());
                assert_eq!(trie.first(), values.first().copied());
                assert_eq!(trie.last(), values.last().copied());
                assert_eq!(
                    trie.count(key),
                    values.iter().filter(|&&v| v == key).count()
                );
                assert_eq!(trie.get(key).is_some(), values.contains(&key));
                assert_eq!(trie.rank(key), values.partition_point(|&v| v < key));
                if bits < 64 {
                    assert_eq!(trie.rank(max + 1), values.len());
                }
                for k in 0..=values.len() {
                    assert_eq!(trie.get_at(k), values.get(k).copied());
                }
            }
            if bits >= 30 {
                let mut trie = BinaryTrie::new(bits);
                let varying = match bits {
                    30 => 20,
                    31 => 30,
                    47 => 0,
                    64 => 40,
                    _ => bits,
                };
                let mask = ((1u128 << varying) - 1) as u64;
                let limit = if matches!(bits, 51 | 52) {
                    GROWTH.last().unwrap().0
                } else {
                    GROWTH[4].0
                };
                for i in 0..=limit + 1 {
                    // The first growth must include the new key's highest bit.
                    let top = if i == GROWTH[0].0 {
                        mask ^ mask >> 1
                    } else {
                        0
                    };
                    let x = max ^ top ^ (rng.rand64() & mask >> 1);
                    trie.insert(x);
                    values.push(x);
                    if GROWTH.iter().any(|&(n, _)| i.abs_diff(n) <= 1) {
                        assert_eq!(trie.count(x), values.iter().filter(|&&v| v == x).count());
                    }
                }
                // The directory can still be narrower than the key width.
                let mut reused = trie.clone();
                assert_eq!(reused.first(), values.iter().min().copied());
                reused.clear();
                reused.insert(0);
                reused.insert(max);
                assert_eq!([0, 1].map(|k| reused.get_at(k)), [Some(0), Some(max)]);
                for (round, xor) in [max / 3, mask, max].into_iter().enumerate() {
                    let mut free = trie.free.clone();
                    free.sort_unstable();
                    assert!(free.windows(2).all(|w| w[0] != w[1]));
                    trie.xor_all(xor);
                    for v in &mut values {
                        *v ^= xor;
                    }
                    if round == 0 {
                        for bit in varying..bits {
                            let absent = values[0] ^ (1 << bit);
                            assert_eq!(
                                trie.rank(absent),
                                values.iter().filter(|&&v| v < absent).count()
                            );
                            assert_eq!(trie.count(absent), 0);
                            assert!(!trie.remove(absent));
                        }
                    }
                    trie.insert(max);
                    values.push(max);
                    values.sort_unstable();
                    for i in (0..values.len()).step_by(257) {
                        let v = values[i];
                        assert_eq!(trie.get_at(i), Some(v));
                        assert_eq!(trie.rank(v), values.partition_point(|&w| w < v));
                        assert!(trie.get(v).is_some());
                    }
                    assert_eq!(trie.first(), values.first().copied());
                    assert_eq!(trie.last(), values.last().copied());
                    for k in [0, max, mask] {
                        assert_eq!(trie.rank(k), values.partition_point(|&w| w < k));
                    }
                    for i in 0..512 {
                        let v = values[rng.random(0..values.len())];
                        let k = v ^ match i % 4 {
                            0 => 0,
                            1 => rng.rand64() & 2047,
                            2 => 1 << rng.random(0..bits),
                            _ => max ^ max >> 1,
                        };
                        let l = values.partition_point(|&w| w < k);
                        let r = values.partition_point(|&w| w <= k);
                        assert_eq!(trie.rank(k), l);
                        assert_eq!(trie.count(k), r - l);
                        if i % 32 < 4 {
                            assert_eq!(trie.min_xor(k), values.iter().map(|w| w ^ k).min());
                        }
                        assert_eq!(trie.remove(k), l < r);
                        if l < r {
                            values.remove(l);
                        } else if i % 4 == 1 {
                            trie.insert(k);
                            values.insert(l, k);
                        }
                    }
                }
                trie.clear();
                assert!(trie.is_empty());
                assert_eq!(trie.get(values[0]), None);
            }
        }
    }

    #[test]
    fn test_min_xor() {
        let mut rng = Xorshift::default();
        for bits in [0, 1, 6, 10, 11, 16, 17, 22, 23, 28, 29, 32, 64] {
            let max = ((1u128 << bits) - 1) as u64;
            let mut set = BinaryTrie::new(bits);
            let mut expected = BTreeSet::new();
            for step in 0..4096 {
                let key = match step % 16 {
                    0 | 1 => 0,
                    2 => 1,
                    3 => 63,
                    4 => 64,
                    5 => 1023,
                    6 => 1024,
                    7 => max,
                    _ => rng.rand64(),
                } & max;
                if step % 256 < 128 {
                    assert_eq!(set.insert_unique(key), expected.insert(key));
                } else {
                    let x = if step % 4 == 0 {
                        key
                    } else {
                        expected.first().copied().unwrap_or(key)
                    };
                    assert_eq!(set.remove(x), expected.remove(&x));
                }
                assert_eq!(set.contains(key), expected.contains(&key));
                assert_eq!(set.len(), expected.len());
                assert_eq!(set.is_empty(), expected.is_empty());
                for x in [key, rng.rand64() & max] {
                    assert_eq!(set.max_xor(x), expected.iter().map(|&v| v ^ x).max());
                    assert_eq!(set.min_xor(x), expected.iter().map(|&v| v ^ x).min());
                }
                if step % 512 == 255 {
                    set.clear();
                    expected.clear();
                }
            }
        }
    }
}
