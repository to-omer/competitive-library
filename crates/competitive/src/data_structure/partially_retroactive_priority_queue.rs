use std::{iter::Flatten, slice::Iter};

/// A max-heap whose past pushes and pops can be edited in logarithmic time.
/// Popping an empty heap has no effect.
#[derive(Debug, Clone)]
pub struct PartiallyRetroactivePriorityQueue<T> {
    values: Vec<Option<T>>,
    tree: Vec<Node>,
}

// A matched push adds one unit of flow until its pop. At zero flow
// all earlier matched pushes have already been consumed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Node {
    sum: i32,
    minimum: i32,
    live: u32,
    removed: u32,
}

const NONE: u32 = u32::MAX;
const EMPTY: Node = Node {
    sum: 0,
    minimum: 0,
    live: NONE,
    removed: NONE,
};

impl Node {
    fn pop(i: usize) -> Self {
        Self {
            sum: -1,
            minimum: -1,
            live: i as u32,
            ..EMPTY
        }
    }

    fn unmatched(i: usize) -> Self {
        Self {
            removed: i as u32,
            ..EMPTY
        }
    }

    fn live(i: usize) -> Self {
        Self {
            live: i as u32,
            ..EMPTY
        }
    }

    fn removed(i: usize) -> Self {
        Self {
            sum: 1,
            removed: i as u32,
            ..EMPTY
        }
    }
}

#[derive(Debug, Clone)]
pub struct Changed<T> {
    pub inserted: [Option<T>; 2],
    pub removed: [Option<T>; 2],
}

impl<T> Changed<T> {
    pub fn inserted(&self) -> Flatten<Iter<'_, Option<T>>> {
        self.inserted.iter().flatten()
    }
    pub fn removed(&self) -> Flatten<Iter<'_, Option<T>>> {
        self.removed.iter().flatten()
    }
}

impl<T> Default for Changed<T> {
    fn default() -> Self {
        Self {
            inserted: [None, None],
            removed: [None, None],
        }
    }
}

impl<T> PartiallyRetroactivePriorityQueue<T>
where
    T: Clone + Ord,
{
    /// The number of time slots must not exceed `i32::MAX`.
    pub fn new(n: usize) -> Self {
        assert!(n <= i32::MAX as usize);
        Self {
            values: vec![None; n],
            tree: vec![EMPTY; if n == 0 { 0 } else { 2 * n.next_power_of_two() }],
        }
    }

    pub fn set_no_op(&mut self, i: usize) -> Changed<T> {
        let mut changed = Changed::default();
        if self.values[i].is_some() {
            changed.removed[0] = self.unset_push(i);
        } else if self.tree[self.tree.len() / 2 + i] != EMPTY {
            changed.inserted[0] = self.unset_pop(i);
        }
        changed
    }

    pub fn set_push(&mut self, i: usize, x: T) -> Changed<T> {
        let mut changed = Changed::default();
        let node = self.tree[self.tree.len() / 2 + i];
        if let Some(old) = &mut self.values[i] {
            // A smaller survivor stays live and a larger matched push stays matched.
            if node.live == i as u32 {
                let decreases = *old >= x;
                changed.removed[0] = self.values[i].take();
                if decreases {
                    self.values[i] = Some(x.clone());
                    changed.inserted[1] = Some(x);
                    self.update(i, Node::live(i));
                    return changed;
                }
                // Promotion only queries matched pushes, so no deletion is needed.
            } else if *old <= x {
                *old = x;
                self.update(i, Node::removed(i));
                return changed;
            } else {
                changed.removed[0] = self.unset_push(i);
            }
        } else if node != EMPTY {
            changed.inserted[0] = self.unset_pop(i);
        }
        let k = if self.tree[1].removed == NONE {
            NONE
        } else {
            self.candidate::<true>(i)
        };
        if k == NONE || self.values[k as usize].as_ref().is_some_and(|v| x <= *v) {
            self.values[i] = Some(x.clone());
            // The slot was empty or its live value increased. Only live maxima can change.
            let mut j = self.tree.len() / 2 + i;
            while j != 0 {
                let live = &mut self.tree[j].live;
                if let Some(Some(y)) = self.values.get(*live as usize)
                    && *y > x
                {
                    break;
                }
                *live = i as u32;
                j /= 2;
            }
            changed.inserted[1] = Some(x);
        } else {
            self.values[i] = Some(x);
            self.update(i, Node::removed(i));
            changed.inserted[1] = self.promote(k);
        }
        changed
    }

    pub fn set_pop(&mut self, i: usize) -> Changed<T> {
        if self.values[i].is_none() && self.tree[self.tree.len() / 2 + i] != EMPTY {
            return Changed::default();
        }
        let mut changed = self.set_no_op(i);
        let k = self.candidate::<false>(i);
        if k == NONE || self.values[k as usize].is_none() {
            self.update(i, Node::unmatched(i));
        } else {
            self.update(i, Node::pop(i));
            changed.removed[1] = self.demote(k);
        }
        changed
    }

    fn unset_pop(&mut self, i: usize) -> Option<T> {
        if self.tree[self.tree.len() / 2 + i].removed == i as u32 {
            self.update(i, EMPTY);
            None
        } else {
            let k = self.candidate::<true>(i);
            self.update(i, EMPTY);
            self.promote(k)
        }
    }

    fn unset_push(&mut self, i: usize) -> Option<T> {
        let value = self.values[i].take();
        if self.tree[self.tree.len() / 2 + i].live == i as u32 {
            self.update(i, EMPTY);
            value
        } else {
            let k = self.candidate::<false>(i);
            self.update(i, EMPTY);
            self.demote(k)
        }
    }

    fn promote(&mut self, i: u32) -> Option<T> {
        let i = i as usize;
        if self.values[i].is_some() {
            self.update(i, Node::live(i));
        } else {
            self.update(i, Node::pop(i));
        }
        self.values[i].clone()
    }

    fn demote(&mut self, i: u32) -> Option<T> {
        let i = i as usize;
        if self.values[i].is_some() {
            self.update(i, Node::removed(i));
        } else {
            self.update(i, Node::unmatched(i));
        }
        self.values[i].clone()
    }

    fn best<const PROMOTE: bool>(&self, a: u32, b: u32) -> u32 {
        let x = self.values.get(a as usize);
        let y = self.values.get(b as usize);
        // NONE ranks below even a pop. Only a minimum query needs to skip it.
        if PROMOTE {
            if x.is_none() {
                return b;
            }
            if y.is_none() {
                return a;
            }
        }
        // The first unmatched pop and the last matched pop have priority.
        let replace = if PROMOTE { x > y } else { x <= y };
        if replace { b } else { a }
    }

    #[inline(always)]
    fn update(&mut self, i: usize, node: Node) {
        let mut j = self.tree.len() / 2 + i;
        self.tree[j] = node;
        while j > 1 {
            j /= 2;
            let (x, y) = (self.tree[2 * j], self.tree[2 * j + 1]);
            let next = Node {
                sum: x.sum + y.sum,
                minimum: x.minimum.min(x.sum + y.minimum),
                live: self.best::<false>(x.live, y.live),
                removed: self.best::<true>(x.removed, y.removed),
            };
            if next == self.tree[j] && next.live != i as u32 && next.removed != i as u32 {
                break;
            }
            self.tree[j] = next;
        }
    }

    // Promote the smallest removed push after the preceding zero, or
    // demote the largest live push before the following zero. An unmatched
    // pop ranks below every push, including the minimum representable value.
    fn candidate<const PROMOTE: bool>(&self, i: usize) -> u32 {
        let base = self.tree.len() / 2;
        let direction = usize::from(PROMOTE);
        let choose = |best, node: Node, left: bool| {
            let other = if PROMOTE { node.removed } else { node.live };
            if left {
                self.best::<PROMOTE>(other, best)
            } else {
                self.best::<PROMOTE>(best, other)
            }
        };
        let leaf = base + i;
        let mut flow = self.tree[leaf].sum;
        let mut best = NONE;
        // A set bit selects a left sibling. Complementing the path selects
        // the right siblings, from the leaf towards the root.
        let mut side = if PROMOTE { base - 1 - i } else { i };
        while side != 0 {
            let node = self.tree[(leaf >> side.trailing_zeros()) ^ 1];
            flow += node.sum;
            best = choose(best, node, !PROMOTE);
            side &= side - 1;
        }
        if PROMOTE {
            flow = -flow;
        }
        if flow == 0 {
            return best;
        }
        let mut side = if PROMOTE { i } else { base - 1 - i };
        while side != 0 {
            let subtree = (leaf >> side.trailing_zeros()) ^ 1;
            let mut j = subtree;
            loop {
                let node = self.tree[j];
                let left_flow = if PROMOTE { flow - node.sum } else { flow };
                if left_flow + node.minimum > 0 {
                    flow = if PROMOTE { left_flow } else { flow + node.sum };
                    best = choose(best, node, PROMOTE);
                    if j == subtree {
                        break;
                    }
                    j ^= 1;
                } else if j >= base {
                    return choose(best, node, PROMOTE);
                } else {
                    j = 2 * j + direction;
                }
            }
            side &= side - 1;
        }
        unreachable!()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::Xorshift;
    use std::collections::BinaryHeap;

    #[derive(Debug, Clone, Copy)]
    enum Query {
        Push(i64),
        Pop,
    }

    fn check(queue: &PartiallyRetroactivePriorityQueue<i64>) -> Vec<i64> {
        let mut values: Vec<_> = queue.tree[queue.tree.len() / 2..]
            .iter()
            .filter(|n| n.live != NONE)
            .filter_map(|n| queue.values[n.live as usize])
            .collect();
        values.sort_unstable();
        values
    }

    #[test]
    fn test_partially_retroactive_priority_queue() {
        let mut rng = Xorshift::default();
        let empty = PartiallyRetroactivePriorityQueue::<i64>::new(0);
        assert!(check(&empty).is_empty());
        for t in 0..100 {
            let n = if t == 0 { 1 } else { rng.random(1..=100) };
            let mut a = vec![None; n];
            let mut prpq = PartiallyRetroactivePriorityQueue::<i64>::new(n);
            let mut pq = Vec::new();
            for step in 0..1000 {
                let i = rng.random(0..n);
                let q = match step {
                    0 => Some(Query::Push(i64::MIN)),
                    1 => Some(Query::Push(i64::MAX)),
                    2 => Some(Query::Pop),
                    _ if step % 11 == 0 => None,
                    _ if rng.gen_bool(t as f64 / 99.) => Some(Query::Push(rng.random(-3..=3))),
                    _ => Some(Query::Pop),
                };
                a[i] = q;
                let changed = match q {
                    None => prpq.set_no_op(i),
                    Some(Query::Push(x)) => prpq.set_push(i, x),
                    Some(Query::Pop) => prpq.set_pop(i),
                };
                for &x in changed.inserted() {
                    pq.push(x);
                }
                for &x in changed.removed() {
                    let i = pq.iter().position(|&y| x == y).unwrap();
                    pq.remove(i);
                }
                pq.sort_unstable();
                let mut heap = BinaryHeap::new();
                for q in &a {
                    match q {
                        Some(Query::Push(x)) => {
                            heap.push(*x);
                        }
                        Some(Query::Pop) => {
                            heap.pop();
                        }
                        None => {}
                    }
                }
                let heap = heap.into_sorted_vec();
                assert_eq!(pq, heap);
                assert_eq!(heap, check(&prpq));
            }
        }
    }
}
