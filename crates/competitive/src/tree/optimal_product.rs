use super::{RootedTree, SemiGroup};
use std::cmp::Ordering;

impl<E> RootedTree<E> {
    /// Maximum product and a parent-before-child order attaining it, in O(n log n)
    /// operations. Multiplication must preserve the objective order on both sides.
    /// `compare(a, b)` must be a total preorder on products of vertex values: Less if
    /// ab > ba and Greater if ab < ba. If ab = ba, as with an identity, choose an
    /// order that keeps it transitive.
    pub fn optimal_product<M>(
        &self,
        value: impl Fn(usize) -> M::T,
        compare: impl Fn(&M::T, &M::T) -> Ordering,
    ) -> (M::T, Vec<usize>)
    where
        M: SemiGroup,
    {
        self.order_blocks(value, compare, M::operate)
    }

    /// Minimum number of inversions and a parent-before-child order attaining it
    /// (0/1 on tree). `counts(v)` returns the numbers of zeros and ones, and v
    /// contributes its zeros followed by its ones. Both total counts and the
    /// minimum must fit in usize.
    pub fn minimum_inversions(
        &self,
        counts: impl Fn(usize) -> (usize, usize),
    ) -> (usize, Vec<usize>) {
        let mut cost = 0;
        let (_, order) = self.order_blocks(
            counts,
            |&(a, b), &(c, d)| {
                // Empty blocks tie with all-zero strings, not with every ratio.
                if b == 0 || d == 0 {
                    (b != 0).cmp(&(d != 0))
                } else {
                    (b as u128 * c as u128).cmp(&(d as u128 * a as u128))
                }
            },
            |&(a, b), &(c, d)| {
                cost += b * c;
                (a + c, b + d)
            },
        );
        (cost, order)
    }

    fn order_blocks<T>(
        &self,
        value: impl Fn(usize) -> T,
        compare: impl Fn(&T, &T) -> Ordering,
        mut product: impl FnMut(&T, &T) -> T,
    ) -> (T, Vec<usize>) {
        let n = self.vertices_size();
        let mut blocks: Vec<_> = (0..n)
            .map(|v| Block {
                value: value(v),
                tail: v as u32,
                child: NONE,
                sibling: NONE,
            })
            .collect();
        let mut next = vec![NONE; n];
        let mut heads = Vec::new();
        for (v, p) in self.bottom_up() {
            // Each child heads a heap of blocks in priority order. Link siblings
            // from last to first so a wide level needs no successive heap inserts.
            heads.clear();
            let mut child = blocks[v].child;
            while child != NONE {
                heads.push(child);
                child = blocks[child as usize].sibling;
            }
            heads.sort_unstable_by(|&a, &b| {
                compare(&blocks[b as usize].value, &blocks[a as usize].value)
            });
            for pair in heads.windows(2) {
                link(&mut blocks, pair[1], pair[0]);
            }
            let mut first = heads.last().copied().unwrap_or(NONE);
            // A descendant that should precede its parent can be placed
            // immediately after it. The combined block may absorb more children.
            while first != NONE {
                let u = first as usize;
                if !compare(&blocks[u].value, &blocks[v].value).is_lt() {
                    break;
                }
                blocks[v].value = product(&blocks[v].value, &blocks[u].value);
                next[blocks[v].tail as usize] = first;
                blocks[v].tail = std::mem::replace(&mut blocks[u].tail, NONE);
                first = pop(&mut blocks, u, &compare);
            }
            blocks[v].child = first;
            if first != NONE {
                blocks[first as usize].sibling = NONE;
            }
            blocks[v].sibling = std::mem::replace(&mut blocks[p].child, v as u32);
        }

        // Priorities now respect every edge. Stable sorting keeps parents first on ties.
        heads.clear();
        for (v, _) in self.bottom_up().rev() {
            if blocks[v].tail != NONE {
                heads.push(v as u32);
            }
        }
        heads.sort_by(|&a, &b| compare(&blocks[a as usize].value, &blocks[b as usize].value));
        let mut order = Vec::with_capacity(n);
        let root = self.root();
        order.push(root);
        for mut v in heads {
            blocks[root].value = product(&blocks[root].value, &blocks[v as usize].value);
            while v != NONE {
                order.push(v as usize);
                v = next[v as usize];
            }
        }
        (blocks.swap_remove(root).value, order)
    }
}

const NONE: u32 = u32::MAX;

struct Block<T> {
    value: T,
    tail: u32,
    child: u32,
    sibling: u32,
}

fn link<T>(blocks: &mut [Block<T>], a: u32, b: u32) {
    blocks[b as usize].sibling = std::mem::replace(&mut blocks[a as usize].child, b);
}

fn pop<T>(blocks: &mut [Block<T>], u: usize, compare: &impl Fn(&T, &T) -> Ordering) -> u32 {
    let meld = |blocks: &mut [Block<T>], mut a: u32, mut b: u32| {
        if compare(&blocks[a as usize].value, &blocks[b as usize].value).is_gt() {
            std::mem::swap(&mut a, &mut b);
        }
        link(blocks, a, b);
        a
    };
    // Two-pass pairing heap. The sibling links store the reversed list of pairs.
    let mut first = blocks[u].child;
    let mut pairs = NONE;
    while first != NONE {
        let b = blocks[first as usize].sibling;
        if b == NONE {
            break;
        }
        let next = blocks[b as usize].sibling;
        first = meld(blocks, first, b);
        if next == NONE {
            break;
        }
        blocks[first as usize].sibling = pairs;
        pairs = first;
        first = next;
    }
    while pairs != NONE {
        let next = blocks[pairs as usize].sibling;
        first = meld(blocks, pairs, first);
        pairs = next;
    }
    first
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        algebra::ConcatenateOperation,
        tools::{
            Xorshift,
            testutil::{for_each_tree, parent_and_depth},
        },
    };
    use std::cmp::Reverse;

    fn best_order<T>(parents: &[usize], order: &[usize], score: impl Fn(&[usize]) -> T) -> T
    where
        T: Ord,
    {
        let n = parents.len();
        let mut seen = vec![false; n + 1];
        seen[n] = true;
        assert_eq!(order.len(), n);
        for &v in order {
            assert!(seen[parents[v]] && !seen[v]);
            seen[v] = true;
        }
        // Too many orders to enumerate.
        if n > 10 {
            return score(order);
        }
        fn search<T>(
            parents: &[usize],
            order: &mut Vec<usize>,
            mask: usize,
            score: &impl Fn(&[usize]) -> T,
        ) -> T
        where
            T: Ord,
        {
            if order.len() == parents.len() {
                return score(order);
            }
            (0..parents.len())
                .filter(|&v| mask >> v & 1 == 0 && mask >> parents[v] & 1 != 0)
                .map(|v| {
                    order.push(v);
                    let result = search(parents, order, mask | 1 << v, score);
                    order.pop();
                    result
                })
                .max()
                .unwrap()
        }
        search(parents, &mut Vec::new(), 1 << n, &score)
    }

    #[test]
    fn optimal_product() {
        let mut rng = Xorshift::default();
        for_each_tree(64, |g| {
            let n = g.vertices_size();
            for root in 0..n {
                let (parents, _) = parent_and_depth(g, root);
                let words: Vec<Vec<u8>> = (0..n)
                    .map(|_| {
                        let len = rng.random(1..=3);
                        rng.random_iter(0..3).take(len).collect()
                    })
                    .collect();
                let (product, order) = g
                    .rooted_tree(root)
                    .optimal_product::<ConcatenateOperation<_>>(
                        |v| words[v].clone(),
                        |a, b| b.iter().chain(a).cmp(a.iter().chain(b)),
                    );
                let score = |order: &[usize]| {
                    order
                        .iter()
                        .flat_map(|&v| &words[v])
                        .copied()
                        .collect::<Vec<_>>()
                };
                assert_eq!(product, score(&order));
                assert_eq!(product, best_order(&parents, &order, score));
            }
        });
    }

    #[test]
    fn minimum_inversions() {
        let mut rng = Xorshift::default();
        for_each_tree(64, |g| {
            let n = g.vertices_size();
            for root in 0..n {
                let (parents, _) = parent_and_depth(g, root);
                for limit in [1, 1 << 26] {
                    let counts: Vec<_> = rng.random_iter((0..=limit, 0..=limit)).take(n).collect();
                    let (cost, order) = g.rooted_tree(root).minimum_inversions(|v| counts[v]);
                    let score = |order: &[usize]| {
                        let mut sum = 0;
                        for (i, &v) in order.iter().enumerate() {
                            for &u in &order[..i] {
                                sum += counts[u].1 * counts[v].0;
                            }
                        }
                        Reverse(sum)
                    };
                    assert_eq!(Reverse(cost), score(&order));
                    assert_eq!(Reverse(cost), best_order(&parents, &order, score));
                }
            }
        });
        let tree = RootedTree::from_ordered_parents([0, 0]);
        let big = 1 << 63;
        let k = 1 << 31;
        for (a, b, cost) in [
            ((1, big), (big, 1), 1),
            ((k, k + 1), (k + 1, k + 2), k * (k + 2)),
            ((k + 1, k + 2), (k, k + 1), k * (k + 2)),
        ] {
            assert_eq!(tree.minimum_inversions(|v| [(0, 0), a, b][v]).0, cost);
        }
    }
}
