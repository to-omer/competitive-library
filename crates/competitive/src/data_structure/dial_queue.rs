/// A min-priority queue for integer keys that are at most `SPAN` above the key
/// most recently removed. Uses O(`SPAN`) extra memory, and removals step through
/// the integers between consecutive keys, so use `RadixHeapU64` for wide ranges.
///
/// For Dijkstra's algorithm, `SPAN` is the largest edge weight.
/// Values with equal keys have no specified removal order.
#[derive(Clone, Debug)]
pub struct DialQueue<const SPAN: usize, T> {
    buckets: Vec<Vec<T>>,
    last: usize,
    len: usize,
}

impl<const SPAN: usize, T> DialQueue<SPAN, T> {
    pub fn new() -> Self {
        Self {
            buckets: (0..=SPAN).map(|_| Vec::new()).collect(),
            last: 0,
            len: 0,
        }
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Inserts a value whose key is at least the key most recently removed (initially zero)
    /// and at most `SPAN` above it.
    ///
    /// # Panics
    ///
    /// Panics if `key` is outside that range.
    pub fn push(&mut self, key: usize, value: T) {
        assert!(key.wrapping_sub(self.last) <= SPAN);
        self.buckets[key % (SPAN + 1)].push(value);
        self.len += 1;
    }

    pub fn pop(&mut self) -> Option<(usize, T)> {
        if self.len == 0 {
            return None;
        }
        self.len -= 1;
        // The keys lie in a window of SPAN + 1 consecutive integers.
        loop {
            if let Some(value) = self.buckets[self.last % (SPAN + 1)].pop() {
                return Some((self.last, value));
            }
            self.last += 1;
        }
    }

    pub fn clear(&mut self) {
        for bucket in &mut self.buckets {
            bucket.clear();
        }
        self.last = 0;
        self.len = 0;
    }
}

impl<const SPAN: usize, T> Default for DialQueue<SPAN, T> {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::DialQueue;
    use crate::tools::Xorshift;

    #[test]
    fn test_dial_queue() {
        macro_rules! check {
            ($span:literal) => {
                let mut rng = Xorshift::default();
                let mut queue = DialQueue::<$span, _>::new();
                let mut expected = Vec::new();
                let mut last = 0;
                for i in 0..200_000 {
                    if rng.random(0..1000) == 0 {
                        queue.clear();
                        expected.clear();
                        last = 0;
                    } else if rng.random(0..2) == 0 {
                        let key = last + [0, $span, rng.random(0..=$span)][i % 3];
                        queue.push(key, i);
                        expected.push((key, i));
                    } else if expected.is_empty() {
                        assert_eq!(queue.pop(), None);
                    } else {
                        let entry = queue.pop().unwrap();
                        last = entry.0;
                        assert_eq!(expected.iter().min().unwrap().0, last);
                        let index = expected.iter().position(|&x| x == entry).unwrap();
                        expected.swap_remove(index);
                    }
                    assert_eq!(queue.len(), expected.len());
                    assert_eq!(queue.is_empty(), expected.is_empty());
                }
            };
        }
        check!(0);
        check!(1);
        check!(100);
    }
}
