use super::Monoid;
use std::{
    collections::VecDeque,
    fmt::{self, Debug, Formatter},
};

/// FIFO aggregation. Use `DequeAggregation` if either end needs both pushes and pops.
pub struct QueueAggregation<M>
where
    M: Monoid,
{
    values: VecDeque<M::T>,
    front: Vec<M::T>,
    back: M::T,
}

impl<M> Clone for QueueAggregation<M>
where
    M: Monoid,
{
    fn clone(&self) -> Self {
        Self {
            values: self.values.clone(),
            front: self.front.clone(),
            back: self.back.clone(),
        }
    }
}

impl<M> Debug for QueueAggregation<M>
where
    M: Monoid<T: Debug>,
{
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.debug_struct("QueueAggregation")
            .field("values", &self.values)
            .field("front", &self.front)
            .field("back", &self.back)
            .finish()
    }
}

impl<M> Default for QueueAggregation<M>
where
    M: Monoid,
{
    fn default() -> Self {
        Self {
            values: VecDeque::new(),
            front: Vec::new(),
            back: M::unit(),
        }
    }
}

impl<M> QueueAggregation<M>
where
    M: Monoid,
{
    pub fn new() -> Self {
        Self::default()
    }
    pub fn len(&self) -> usize {
        self.values.len()
    }
    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }
    pub fn fold_all(&self) -> M::T {
        M::operate(self.front.last().unwrap_or(&M::unit()), &self.back)
    }
    pub fn last(&self) -> Option<&M::T> {
        self.values.back()
    }
    pub fn push(&mut self, value: M::T) {
        self.back = M::operate(&self.back, &value);
        self.values.push_back(value);
    }
    pub fn pop(&mut self) -> Option<M::T> {
        let value = self.values.pop_front()?;
        if self.front.pop().is_none() {
            self.back = M::unit();
            self.front.reserve(self.values.len());
            for x in self.values.iter().rev() {
                let fold = M::operate(x, self.front.last().unwrap_or(&M::unit()));
                self.front.push(fold);
            }
        }
        Some(value)
    }
}

/// Aggregation with pushes and pops at both ends. For FIFO use `QueueAggregation`.
pub struct DequeAggregation<M>
where
    M: Monoid,
{
    values: VecDeque<(M::T, M::T)>,
    // The first `front` entries hold suffix folds, the remaining ones prefix folds.
    front: usize,
}

impl<M> Clone for DequeAggregation<M>
where
    M: Monoid,
{
    fn clone(&self) -> Self {
        Self {
            values: self.values.clone(),
            front: self.front,
        }
    }
}

impl<M> Debug for DequeAggregation<M>
where
    M: Monoid<T: Debug>,
{
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.debug_struct("DequeAggregation")
            .field("values", &self.values)
            .field("front", &self.front)
            .finish()
    }
}

impl<M> Default for DequeAggregation<M>
where
    M: Monoid,
{
    fn default() -> Self {
        Self::with_capacity(0)
    }
}

impl<M> DequeAggregation<M>
where
    M: Monoid,
{
    pub fn new() -> Self {
        Self::default()
    }
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            values: VecDeque::with_capacity(capacity),
            front: 0,
        }
    }
    pub fn len(&self) -> usize {
        self.values.len()
    }
    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }
    pub fn fold_all(&self) -> M::T {
        if self.front == 0 {
            return self.values.back().map_or_else(M::unit, |t| t.1.clone());
        }
        let left = &self.values[0].1;
        if self.front == self.len() {
            left.clone()
        } else {
            M::operate(left, &self.values.back().unwrap().1)
        }
    }
    pub fn front(&self) -> Option<&M::T> {
        self.values.front().map(|t| &t.0)
    }
    pub fn back(&self) -> Option<&M::T> {
        self.values.back().map(|t| &t.0)
    }
    pub fn push_front(&mut self, value: M::T) {
        let fold = if self.front == 0 {
            value.clone()
        } else {
            M::operate(&value, &self.values[0].1)
        };
        self.values.push_front((value, fold));
        self.front += 1;
    }
    pub fn push_back(&mut self, value: M::T) {
        let fold = if self.front == self.len() {
            value.clone()
        } else {
            M::operate(&self.values.back().unwrap().1, &value)
        };
        self.values.push_back((value, fold));
    }
    pub fn pop_front(&mut self) -> Option<M::T> {
        let value = self.values.pop_front()?.0;
        if self.front == 0 {
            self.rebuild();
        } else {
            self.front -= 1;
        }
        Some(value)
    }
    pub fn pop_back(&mut self) -> Option<M::T> {
        let value = self.values.pop_back()?.0;
        if self.front > self.len() {
            self.rebuild();
        }
        Some(value)
    }

    fn rebuild(&mut self) {
        self.front = self.len() / 2;
        let mut fold = M::unit();
        for (x, f) in self.values.iter_mut().take(self.front).rev() {
            fold = M::operate(x, &fold);
            *f = fold.clone();
        }
        fold = M::unit();
        for (x, f) in self.values.iter_mut().skip(self.front) {
            fold = M::operate(&fold, x);
            *f = fold.clone();
        }
    }
}

#[cfg(kani)]
mod verification {
    use super::*;
    use crate::algebra::LogicalLinearOperation;

    macro_rules! proof_deque_rebalance {
        ($name:ident, $len:expr, $push:ident, $pop:ident, $initial_front:expr) => {
            #[kani::proof]
            #[kani::unwind(6)]
            fn $name() {
                let mut values: [(u8, u8); $len] = kani::any();
                let added: (u8, u8) = kani::any();
                let push_front: bool = kani::any();
                let input: u8 = kani::any();
                let mut deque = DequeAggregation::<LogicalLinearOperation<u8>>::new();
                kani::assert(
                    deque.pop_front().is_none() && deque.pop_back().is_none(),
                    "Both removal directions return None on an empty DequeAggregation",
                );
                for &value in &values {
                    deque.$push(value);
                }
                if $initial_front {
                    values.reverse();
                }
                let (left, right) = if $initial_front {
                    (0, $len - 1)
                } else {
                    (1, $len)
                };
                kani::assert(
                    deque.$pop() == Some(values[if $initial_front { $len - 1 } else { 0 }]),
                    concat!(
                        "For all ", stringify!($len),
                        " u8 bitwise affine maps inserted with ", stringify!($push),
                        ", ", stringify!($pop), " rebalances and returns the opposite endpoint"
                    ),
                );
                if push_front {
                    deque.push_front(added);
                } else {
                    deque.push_back(added);
                }
                let mut output = input;
                if push_front {
                    output = (output & added.0) ^ added.1;
                }
                for &(mask, xor) in &values[left..right] {
                    output = (output & mask) ^ xor;
                }
                if !push_front {
                    output = (output & added.0) ^ added.1;
                }
                kani::assert(
                    deque.len() == $len
                        && !deque.is_empty()
                        && deque.front() == Some(if push_front { &added } else { &values[left] })
                        && deque.back() == Some(if push_front { &values[right - 1] } else { &added })
                        && LogicalLinearOperation::eval(&deque.fold_all(), &input) == output,
                    concat!(
                        "After an endpoint removal and insertion from a ", stringify!($len),
                        "-element deque, length, endpoints and noncommutative aggregate match the logical order"
                    ),
                );
                kani::cover!(deque.front != 0 && deque.front != deque.len());
                kani::cover!(
                    ((input & values[0].0) ^ values[0].1) & values[1].0 ^ values[1].1
                        != ((input & values[1].0) ^ values[1].1) & values[0].0 ^ values[0].1
                );
            }
        };
    }

    // The rebuilt lengths cover both parities.
    proof_deque_rebalance!(proof_deque_front_three, 3, push_back, pop_front, false);
    proof_deque_rebalance!(proof_deque_front_four, 4, push_back, pop_front, false);
    proof_deque_rebalance!(proof_deque_back_three, 3, push_front, pop_back, true);
    proof_deque_rebalance!(proof_deque_back_four, 4, push_front, pop_back, true);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        algebra::LogicalLinearOperation,
        tools::{Xorshift, testutil::exhaustive_sequences},
    };

    #[test]
    fn test_queue_aggregation() {
        let maps = [(0u8, 0u8), (0, u8::MAX), (u8::MAX, 0), (u8::MAX, u8::MAX)];
        for values in exhaustive_sequences(maps, 4..=4) {
            for pops in 0..=3 {
                let mut queue = QueueAggregation::<LogicalLinearOperation<u8>>::new();
                let mut expected = VecDeque::new();
                assert_eq!(queue.pop(), None);
                for &value in &values[..3] {
                    queue.push(value);
                    expected.push_back(value);
                }
                for _ in 0..pops {
                    assert_eq!(queue.pop(), expected.pop_front());
                }
                queue.push(values[3]);
                expected.push_back(values[3]);
                loop {
                    assert_eq!(queue.len(), expected.len());
                    assert_eq!(queue.is_empty(), expected.is_empty());
                    assert_eq!(queue.last(), expected.back());
                    let (mask, xor) = queue.fold_all();
                    for input in [0, u8::MAX] {
                        let output = expected
                            .iter()
                            .fold(input, |value, &(mask, xor)| (value & mask) ^ xor);
                        assert_eq!((input & mask) ^ xor, output);
                    }
                    let value = expected.pop_front();
                    assert_eq!(queue.pop(), value);
                    if value.is_none() {
                        break;
                    }
                }
            }
        }
    }

    #[test]
    fn test_deque_aggregation() {
        let mut rng = Xorshift::default();
        let mut deque = DequeAggregation::<LogicalLinearOperation<u8>>::with_capacity(1);
        let mut expected = VecDeque::new();
        for i in 0..16384 {
            let op = match i % 512 {
                0..=63 => 0,
                64..=127 => 3,
                128..=191 => 1,
                192..=255 => 2,
                _ => rng.random(0..4),
            };
            let x = match i % 5 {
                0 => (0, u8::MAX),
                1 => (u8::MAX, u8::MAX),
                _ => rng.random((.., ..)),
            };
            match op {
                0 => {
                    deque.push_front(x);
                    expected.push_front(x);
                }
                1 => {
                    deque.push_back(x);
                    expected.push_back(x);
                }
                2 => assert_eq!(deque.pop_front(), expected.pop_front()),
                _ => assert_eq!(deque.pop_back(), expected.pop_back()),
            }
            assert_eq!(deque.front(), expected.front());
            assert_eq!(deque.back(), expected.back());
            assert_eq!(deque.len(), expected.len());
            assert_eq!(deque.is_empty(), expected.is_empty());
            let (mask, xor) = deque.fold_all();
            for input in [0, u8::MAX] {
                let output = expected.iter().fold(input, |x, &(a, b)| (x & a) ^ b);
                assert_eq!((input & mask) ^ xor, output);
            }
        }
    }
}
