use std::collections::BinaryHeap;

/// A priority queue whose default value is empty. All instances must order items
/// alike, and equal peek results must denote interchangeable items.
pub trait RemovableHeapBackend: Default {
    type Item;
    type Peek<'a>: PartialEq
    where
        Self: 'a;

    fn with_capacity(capacity: usize) -> Self;
    fn len(&self) -> usize;
    fn is_empty(&self) -> bool {
        self.len() == 0
    }
    fn clear(&mut self);
    fn push(&mut self, value: Self::Item);
    fn peek(&self) -> Option<Self::Peek<'_>>;
    fn pop(&mut self) -> Option<Self::Item>;
}

/// Adds lazy deletion by value to a priority queue.
/// Removed values can occupy space until they reach the top or the heap is cleared.
#[derive(Clone, Debug, Default)]
pub struct RemovableHeap<H> {
    values: H,
    removed: H,
}

impl<H> RemovableHeap<H>
where
    H: RemovableHeapBackend,
{
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            values: H::with_capacity(capacity),
            removed: H::default(),
        }
    }

    pub fn len(&self) -> usize {
        self.values.len() - self.removed.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn clear(&mut self) {
        self.values.clear();
        self.removed.clear();
    }

    pub fn push(&mut self, value: H::Item) {
        self.values.push(value);
    }

    pub fn peek(&mut self) -> Option<H::Peek<'_>> {
        self.normalize();
        self.values.peek()
    }

    pub fn pop(&mut self) -> Option<H::Item> {
        self.normalize();
        self.values.pop()
    }

    /// Removes one occurrence of `value`, which must be present.
    pub fn remove(&mut self, value: H::Item) {
        self.removed.push(value);
    }

    fn normalize(&mut self) {
        if self.is_empty() {
            self.clear();
            return;
        }
        while matches!((self.removed.peek(), self.values.peek()), (Some(x), Some(y)) if x == y) {
            self.values.pop();
            self.removed.pop();
        }
    }
}

impl<H, T> FromIterator<T> for RemovableHeap<H>
where
    H: Default + FromIterator<T>,
{
    fn from_iter<I: IntoIterator<Item = T>>(iter: I) -> Self {
        Self {
            values: iter.into_iter().collect(),
            removed: H::default(),
        }
    }
}

impl<T> RemovableHeapBackend for BinaryHeap<T>
where
    T: Ord,
{
    type Item = T;
    type Peek<'a>
        = &'a T
    where
        T: 'a;

    fn with_capacity(capacity: usize) -> Self {
        Self::with_capacity(capacity)
    }

    fn len(&self) -> usize {
        self.len()
    }

    fn clear(&mut self) {
        self.clear();
    }

    fn push(&mut self, value: Self::Item) {
        self.push(value);
    }

    fn peek(&self) -> Option<Self::Peek<'_>> {
        self.peek()
    }

    fn pop(&mut self) -> Option<Self::Item> {
        self.pop()
    }
}

#[cfg(test)]
mod tests {
    use super::RemovableHeap;
    use crate::tools::{Xorshift, testutil::sequence_cases};
    use std::collections::BinaryHeap;

    #[test]
    fn test_removable_heap() {
        let mut rng = Xorshift::default();
        for mut values in sequence_cases(&mut Xorshift::default(), i32::MIN..=i32::MAX, 0..=2049) {
            let mut heap: RemovableHeap<BinaryHeap<_>> = values.iter().copied().collect();
            while !values.is_empty() {
                let i = rng.random(0..values.len());
                if rng.random(0..2) == 0 {
                    heap.push(values[i]);
                    values.push(values[i]);
                }
                heap.remove(values.swap_remove(i));
                assert_eq!(heap.len(), values.len());
                assert_eq!(heap.peek(), values.iter().max());
                if !values.is_empty() {
                    let i = (0..values.len()).max_by_key(|&i| values[i]).unwrap();
                    assert_eq!(heap.pop(), Some(values.swap_remove(i)));
                }
            }
            assert!(heap.is_empty());
            assert_eq!(heap.pop(), None);
            heap.push(i32::MAX);
            heap.push(i32::MIN);
            heap.remove(i32::MIN);
            heap.clear();
            assert_eq!(heap.peek(), None);
            assert!(heap.is_empty());
        }
    }
}
