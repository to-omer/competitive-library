#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[must_use]
pub struct PersistentQueueVersion {
    tail: u32,
    len: u32,
    front: u32,
    remaining: u32,
    next: u32,
    steps: u32,
}

/// Branching FIFO queue with constant-time push and peek, and logarithmic-time pop.
#[derive(Clone, Debug)]
pub struct PersistentQueue<T> {
    nodes: Vec<Node<T>>,
}

impl<T> Default for PersistentQueue<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> PersistentQueue<T> {
    const BLOCK: u32 = 12;

    pub fn new() -> Self {
        Self::with_capacity(0)
    }

    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            nodes: Vec::with_capacity(capacity),
        }
    }

    pub fn base(&self) -> PersistentQueueVersion {
        PersistentQueueVersion {
            tail: 0,
            len: 0,
            front: 0,
            remaining: 0,
            next: 0,
            steps: 0,
        }
    }

    pub fn len(&self, version: PersistentQueueVersion) -> usize {
        version.len as usize
    }

    pub fn is_empty(&self, version: PersistentQueueVersion) -> bool {
        version.len == 0
    }

    pub fn push(
        &mut self,
        mut version: PersistentQueueVersion,
        value: T,
    ) -> PersistentQueueVersion {
        let parent = version.tail;
        let mut jump = parent;
        let mut span = 1;
        // Coalesce two equal jumps and the new edge into one jump of length 2^k - 1.
        // A climb stops at the end of the second block.
        if version.len > 2 * Self::BLOCK {
            let a = &self.nodes[parent as usize];
            if a.span < version.len {
                let b = &self.nodes[a.jump as usize];
                if a.span == b.span {
                    jump = b.jump;
                    span += 2 * a.span;
                }
            }
        }
        let tail = self.nodes.len() as u32;
        self.nodes.push(Node {
            value,
            parent,
            jump,
            span,
        });
        version.tail = tail;
        // The front and next pointers address the ends of two consecutive blocks.
        if version.remaining == version.len && version.len < Self::BLOCK {
            version.front = tail;
            version.remaining += 1;
        } else if version.len - version.remaining < Self::BLOCK {
            version.next = tail;
        }
        version.len += 1;
        version
    }

    pub fn peek(&self, version: PersistentQueueVersion) -> Option<&T> {
        if self.is_empty(version) {
            return None;
        }
        let mut id = version.front;
        for _ in 1..version.remaining {
            id = self.nodes[id as usize].parent;
        }
        Some(&self.nodes[id as usize].value)
    }

    pub fn pop(&self, mut version: PersistentQueueVersion) -> Option<(&T, PersistentQueueVersion)> {
        let value = self.peek(version)?;
        version.len -= 1;
        if version.len == 0 {
            return Some((value, self.base()));
        }
        version.remaining -= 1;
        // Spread the climb to the next block across pops, including on branching histories.
        let mut budget = 3;
        while version.steps != 0 {
            let node = &self.nodes[version.next as usize];
            version.next = if node.span <= version.steps {
                version.steps -= node.span;
                node.jump
            } else {
                version.steps -= 1;
                node.parent
            };
            budget -= 1;
            if budget == 0 && version.remaining != 0 {
                break;
            }
        }
        if version.remaining == 0 {
            version.front = version.next;
            version.remaining = version.len.min(Self::BLOCK);
            version.next = version.tail;
            version.steps = version.len.saturating_sub(2 * Self::BLOCK);
        }
        Some((value, version))
    }
}

#[derive(Clone, Debug)]
struct Node<T> {
    value: T,
    parent: u32,
    jump: u32,
    span: u32,
}

#[cfg(test)]
mod tests {
    use super::PersistentQueue;
    use crate::tools::Xorshift;
    use std::collections::VecDeque;

    #[test]
    fn test_persistent_queue() {
        let mut rng = Xorshift::default();
        for n in [0, 1, 2, 3, 64, 1024, 8192] {
            let mut q = PersistentQueue::new();
            let mut versions = vec![(q.base(), VecDeque::new())];
            for i in 0..n {
                let parent = if i < n / 3 { i } else { rng.random(0..=i) };
                let (v, mut expected) = versions[parent].clone();
                let next = if expected.is_empty() || i < n / 4 || rng.gen_bool(0.5) {
                    let x = [0, u32::MAX, rng.rand64() as u32][i % 3];
                    expected.push_back(x);
                    q.push(v, x)
                } else {
                    let (&x, next) = q.pop(v).unwrap();
                    assert_eq!(Some(x), expected.pop_front());
                    next
                };
                versions.push((next, expected));
            }
            for (i, (mut v, expected)) in versions.into_iter().enumerate() {
                assert_eq!(q.len(v), expected.len());
                assert_eq!(q.is_empty(v), expected.is_empty());
                assert_eq!(q.peek(v), expected.front());
                if expected.is_empty() || i.is_power_of_two() || i == n {
                    for x in expected {
                        let (&value, next) = q.pop(v).unwrap();
                        assert_eq!(value, x);
                        v = next;
                    }
                    assert_eq!(q.pop(v), None);
                    assert_eq!(v, q.base());
                }
            }
        }
        // A climb over 2^18 elements takes more steps than one block of pops provides.
        let mut q = PersistentQueue::new();
        let mut v = (0..1 << 18).fold(q.base(), |v, x| q.push(v, x));
        for x in 0..64 {
            let (&value, next) = q.pop(v).unwrap();
            assert_eq!(value, x);
            v = next;
        }
    }
}
