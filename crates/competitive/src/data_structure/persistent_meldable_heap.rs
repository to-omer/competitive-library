#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[must_use]
pub struct PersistentMeldableHeapVersion(u32);

/// Min-priority queues ordered by key. Pushes, pops, and melds keep their operands
/// and take time logarithmic in the number of entries.
///
/// Values with equal keys have no specified removal order.
#[derive(Clone, Debug)]
pub struct PersistentMeldableHeap<K, V> {
    nodes: Vec<Node<K, V>>,
}

impl<K, V> Default for PersistentMeldableHeap<K, V> {
    fn default() -> Self {
        Self::new()
    }
}

impl<K, V> PersistentMeldableHeap<K, V> {
    pub fn new() -> Self {
        Self::with_capacity(0)
    }

    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            nodes: Vec::with_capacity(capacity),
        }
    }

    pub fn base(&self) -> PersistentMeldableHeapVersion {
        PersistentMeldableHeapVersion(0)
    }

    pub fn is_empty(&self, version: PersistentMeldableHeapVersion) -> bool {
        version == self.base()
    }

    #[inline]
    pub fn peek(&self, version: PersistentMeldableHeapVersion) -> Option<(&K, &V)> {
        self.split_min(version).map(|(entry, ..)| entry)
    }

    /// Returns the minimum and two heaps that together hold the other entries,
    /// in constant time.
    #[inline]
    pub fn split_min(
        &self,
        version: PersistentMeldableHeapVersion,
    ) -> Option<(
        (&K, &V),
        PersistentMeldableHeapVersion,
        PersistentMeldableHeapVersion,
    )> {
        let node = &self.nodes[version.0.checked_sub(1)? as usize];
        Some(((&node.key, &node.value), node.left, node.right))
    }
}

impl<K, V> PersistentMeldableHeap<K, V>
where
    K: Ord,
{
    /// Creates a heap of the given entries in linear time.
    pub fn heapify(
        &mut self,
        entries: impl IntoIterator<Item = (K, V)>,
    ) -> PersistentMeldableHeapVersion {
        let base = self.base();
        let start = self.nodes.len();
        self.nodes
            .extend(entries.into_iter().map(|(key, value)| Node {
                key,
                value,
                rank: 1,
                left: base,
                right: base,
            }));
        let nodes = &mut self.nodes[start..];
        if nodes.is_empty() {
            return base;
        }
        for i in (0..nodes.len() / 2).rev() {
            let mut parent = i;
            while 2 * parent + 1 < nodes.len() {
                let mut child = 2 * parent + 1;
                if child + 1 < nodes.len() && nodes[child + 1].key < nodes[child].key {
                    child += 1;
                }
                if nodes[child].key >= nodes[parent].key {
                    break;
                }
                nodes.swap(parent, child);
                parent = child;
            }
        }
        for i in (0..nodes.len() / 2).rev() {
            let child = 2 * i + 1;
            nodes[i].left = PersistentMeldableHeapVersion((start + child + 1) as u32);
            if child + 1 < nodes.len() {
                nodes[i].right = PersistentMeldableHeapVersion((start + child + 2) as u32);
                nodes[i].rank += nodes[child + 1].rank;
            }
        }
        PersistentMeldableHeapVersion(start as u32 + 1)
    }
}

impl<K, V> PersistentMeldableHeap<K, V>
where
    K: Clone + Ord,
    V: Clone,
{
    pub fn push(
        &mut self,
        version: PersistentMeldableHeapVersion,
        key: K,
        value: V,
    ) -> PersistentMeldableHeapVersion {
        let entry = self.heapify([(key, value)]);
        self.meld(version, entry)
    }

    pub fn pop(
        &mut self,
        version: PersistentMeldableHeapVersion,
    ) -> Option<((K, V), PersistentMeldableHeapVersion)> {
        let ((key, value), left, right) = self.split_min(version)?;
        let entry = (key.clone(), value.clone());
        Some((entry, self.meld(left, right)))
    }

    pub fn meld(
        &mut self,
        mut a: PersistentMeldableHeapVersion,
        mut b: PersistentMeldableHeapVersion,
    ) -> PersistentMeldableHeapVersion {
        let start = self.nodes.len();
        while !self.is_empty(a) && !self.is_empty(b) {
            if self.nodes[a.0 as usize - 1].key > self.nodes[b.0 as usize - 1].key {
                std::mem::swap(&mut a, &mut b);
            }
            let node = self.nodes[a.0 as usize - 1].clone();
            a = node.right;
            self.nodes.push(node);
        }
        let mut right = if self.is_empty(a) { b } else { a };
        // The copied nodes form the right spine from top to bottom.
        for i in (start..self.nodes.len()).rev() {
            let mut left = self.nodes[i].left;
            if self.rank(left) < self.rank(right) {
                std::mem::swap(&mut left, &mut right);
            }
            let rank = self.rank(right) + 1;
            let node = &mut self.nodes[i];
            (node.rank, node.left, node.right) = (rank, left, right);
            right = PersistentMeldableHeapVersion(i as u32 + 1);
        }
        right
    }
}

impl<K, V> PersistentMeldableHeap<K, V> {
    fn rank(&self, version: PersistentMeldableHeapVersion) -> u32 {
        if self.is_empty(version) {
            0
        } else {
            self.nodes[version.0 as usize - 1].rank
        }
    }
}

// In a leftist heap, the rank is the length of the right spine,
// and a left child never has a smaller rank than its sibling.
#[derive(Clone, Debug)]
struct Node<K, V> {
    key: K,
    value: V,
    rank: u32,
    left: PersistentMeldableHeapVersion,
    right: PersistentMeldableHeapVersion,
}

#[cfg(test)]
mod tests {
    use super::PersistentMeldableHeap;
    use crate::tools::Xorshift;

    #[test]
    fn test_persistent_meldable_heap() {
        let mut rng = Xorshift::default();
        for max in [0, 10, u64::MAX] {
            let mut heap = PersistentMeldableHeap::new();
            let mut versions = vec![(heap.base(), Vec::new())];
            for i in 0..8192 {
                let index = rng.random(0..=i);
                let (a, ref left) = versions[index];
                let (b, ref right) = versions[[0, index, rng.random(0..=i)][i % 3]];
                let mut expected = left.clone();
                let version = match rng.random(0..5) {
                    0 => {
                        let len = [0, 1, rng.random(2..=100)][i % 3];
                        expected = rng.random_iter((0..=max, 0..100)).take(len).collect();
                        heap.heapify(expected.iter().copied())
                    }
                    1 if left.len() + right.len() <= 400 => {
                        expected.extend(right);
                        heap.meld(a, b)
                    }
                    2 | 3 if !left.is_empty() => {
                        let (entry, version) = heap.pop(a).unwrap();
                        let index = expected.iter().position(|&x| x == entry).unwrap();
                        expected.swap_remove(index);
                        version
                    }
                    _ => {
                        let key = [max, rng.random(0..=max)][i % 2];
                        expected.push((key, i));
                        heap.push(a, key, i)
                    }
                };
                versions.push((version, expected));
            }
            for (mut version, mut expected) in versions {
                assert_eq!(heap.is_empty(version), expected.is_empty());
                let mut entries = Vec::new();
                while let Some((entry, rest)) = heap.pop(version) {
                    assert_eq!(heap.peek(version), Some((&entry.0, &entry.1)));
                    entries.push(entry);
                    version = rest;
                }
                assert_eq!(heap.peek(version), None);
                assert!(entries.is_sorted_by_key(|entry| entry.0));
                entries.sort_unstable();
                expected.sort_unstable();
                assert_eq!(entries, expected);
            }
            for node in &heap.nodes {
                assert!(heap.rank(node.left) >= heap.rank(node.right));
                assert_eq!(node.rank, heap.rank(node.right) + 1);
            }
        }
    }
}
