use super::Monoid;
use std::collections::VecDeque;

/// A trie over 0..char_size. Finish insertion before constructing the Aho-Corasick automaton.
#[derive(Debug, Clone)]
pub struct Trie {
    char_size: usize,
    edges: Vec<Edge>,
    branches: Vec<u32>,
    parents: Vec<u32>,
    // One full row per node, filled by build_failure.
    automaton: Vec<u32>,
}

#[derive(Clone, Copy, Debug, Default)]
struct Edge {
    symbol: u32,
    // A positive ID is the only child. !row denotes a branching node.
    child: i32,
}

impl Trie {
    pub fn new(char_size: usize) -> Self {
        Self::with_capacity(char_size, 0)
    }
    pub fn with_capacity(char_size: usize, capacity: usize) -> Self {
        let mut edges = Vec::with_capacity(capacity + 1);
        let mut parents = Vec::with_capacity(capacity + 1);
        edges.push(Edge::default());
        parents.push(0);
        Self {
            char_size,
            edges,
            parents,
            branches: Vec::new(),
            automaton: Vec::new(),
        }
    }
    pub fn insert_once_at(&mut self, node: usize, ch: usize) -> usize {
        let next = self.child(node, ch);
        if next != 0 {
            return next;
        }
        let u = self.edges.len();
        let edge = &mut self.edges[node];
        if edge.child == 0 {
            *edge = Edge {
                symbol: ch as u32,
                child: u as i32,
            };
        } else {
            if edge.child > 0 {
                let offset = self.branches.len();
                self.branches.resize(offset + self.char_size, 0);
                self.branches[offset + edge.symbol as usize] = edge.child as u32;
                edge.child = !((offset / self.char_size) as i32);
            }
            self.branches[!edge.child as usize * self.char_size + ch] = u as u32;
        }
        self.parents.push(node as u32);
        self.edges.push(Edge::default());
        u
    }
    pub fn insert_at<I>(&mut self, mut node: usize, iter: I) -> Vec<usize>
    where
        I: IntoIterator<Item = usize>,
    {
        let mut path = Vec::new();
        for ch in iter.into_iter() {
            path.push(node);
            node = self.insert_once_at(node, ch);
        }
        path.push(node);
        path
    }
    pub fn insert<I>(&mut self, iter: I) -> Vec<usize>
    where
        I: IntoIterator<Item = usize>,
    {
        self.insert_at(0, iter)
    }
    pub fn find_at<I>(&self, mut node: usize, iter: I) -> Result<usize, usize>
    where
        I: IntoIterator<Item = usize>,
    {
        for ch in iter.into_iter() {
            if let Some(nnode) = self.next_node(node, ch) {
                node = nnode;
            } else {
                return Err(node);
            }
        }
        Ok(node)
    }
    pub fn find<I>(&self, iter: I) -> Result<usize, usize>
    where
        I: IntoIterator<Item = usize>,
    {
        self.find_at(0, iter)
    }
    pub fn next_node(&self, node: usize, ch: usize) -> Option<usize> {
        if let Some(&next) = self.automaton.get(node * self.char_size + ch) {
            return Some(next as usize);
        }
        let next = self.child(node, ch);
        (next != 0).then_some(next)
    }
    pub fn node_size(&self) -> usize {
        self.edges.len()
    }
    pub fn edges(&self) -> Vec<(usize, usize)> {
        let mut edges = Vec::with_capacity(self.node_size() - 1);
        let mut stack = vec![0usize];
        while let Some(node) = stack.pop() {
            for (_, next) in self.children(node).rev() {
                edges.push((node, next));
                stack.push(next);
            }
        }
        edges
    }
    /// Consumes the trie and returns its parents and failure links, both rooted at 0.
    pub fn into_links(mut self) -> (Vec<u32>, Vec<u32>) {
        let mut links = vec![0; self.node_size()];
        let mut queue = VecDeque::from([(0u32, 0u32)]);
        while let Some((node, link)) = queue.pop_front() {
            let (node, link) = (node as usize, link as usize);
            for (ch, next) in self.children(node) {
                let mut suffix = link;
                let mut target = if node == 0 { 0 } else { self.child(suffix, ch) };
                while suffix != 0 && target == 0 {
                    suffix = links[suffix] as usize;
                    target = self.child(suffix, ch);
                }
                links[next] = target as u32;
                queue.push_back((next as u32, target as u32));
            }
            // A branching node borrows missing entries from its link to shorten later walks.
            let (to, from) = (self.edges[node].child, self.edges[link].child);
            if node != 0 && to < 0 && from < 0 {
                let to = !to as usize * self.char_size;
                let from = !from as usize * self.char_size;
                for ch in 0..self.char_size {
                    if self.branches[to + ch] == 0 {
                        self.branches[to + ch] = self.branches[from + ch];
                    }
                }
            }
        }
        (self.parents, links)
    }
    /// Completes next_node for every symbol and returns the failure links.
    /// Aggregates each node with its proper suffixes in decreasing length order.
    pub fn build_failure<M>(&mut self, dp: &mut [M::T]) -> Vec<u32>
    where
        M: Monoid,
    {
        let width = self.char_size;
        let mut automaton = vec![0; self.node_size() * width];
        let mut links = vec![0; self.node_size()];
        let mut queue = VecDeque::from([0]);
        while let Some(node) = queue.pop_front() {
            let row = node * width;
            if node != 0 {
                let link = links[node] as usize;
                dp[node] = M::operate(&dp[node], &dp[link]);
                automaton.copy_within(link * width..(link + 1) * width, row);
            }
            for (ch, next) in self.children(node) {
                links[next] = automaton[row + ch];
                automaton[row + ch] = next as u32;
                queue.push_back(next);
            }
        }
        self.automaton = automaton;
        links
    }
    fn child(&self, node: usize, ch: usize) -> usize {
        let edge = self.edges[node];
        if edge.child < 0 {
            self.branches[!edge.child as usize * self.char_size + ch] as usize
        } else if edge.symbol as usize == ch {
            edge.child as usize
        } else {
            0
        }
    }
    fn children(&self, node: usize) -> impl DoubleEndedIterator<Item = (usize, usize)> + '_ {
        let edge = self.edges[node];
        let symbols = if edge.child < 0 {
            0..self.char_size
        } else {
            edge.symbol as usize..edge.symbol as usize + usize::from(edge.child != 0)
        };
        symbols
            .map(move |ch| (ch, self.child(node, ch)))
            .filter(|&(_, next)| next != 0)
    }
}

#[cfg(kani)]
mod verification {
    use super::*;

    fn check_failure_two_binary_branches<const LEFT: usize, const RIGHT: usize>() {
        use crate::algebra::BitOrOperation;

        let left = LEFT;
        let right = RIGHT;
        // Prefixes of the two words [0, left] and [1, right], with fixed node IDs.
        let mut trie = Trie::with_capacity(2, 4);
        trie.insert_once_at(0, 0);
        trie.insert_once_at(0, 1);
        trie.insert_once_at(1, left);
        trie.insert_once_at(2, right);
        let original: [u8; 5] = kani::any();
        let mut labels = original;
        let links = trie.build_failure::<BitOrOperation<u8>>(&mut labels);
        kani::assert(
            links[0] == 0
                && links[1] == 0
                && links[2] == 0
                && links[3] as usize == left + 1
                && links[4] as usize == right + 1,
            "In all four binary tries the returned links point to the longest proper stored suffix, with the root linking to itself",
        );
        kani::assert(
            labels[0] == original[0]
                && labels[1] == (original[1] | original[0])
                && labels[2] == (original[2] | original[0])
                && labels[3] == (original[3] | original[left + 1] | original[0])
                && labels[4] == (original[4] | original[right + 1] | original[0]),
            "For all four tries formed by binary words 0a and 1b and arbitrary u8 node labels, failure construction aggregates exactly the labels of every stored suffix, including the node and root",
        );
        let words = [[0usize; 2], [0, 0], [1, 0], [0, left], [1, right]];
        let lengths = [0, 1, 1, 2, 2];
        let node = kani::any::<u8>() as usize;
        kani::assume(node < 5);
        let symbol = usize::from(kani::any::<bool>());
        let last = if lengths[node] == 1 {
            words[node][0]
        } else {
            words[node][1]
        };
        let expected = if lengths[node] > 0 && last == 0 && symbol == left {
            3
        } else if lengths[node] > 0 && last == 1 && symbol == right {
            4
        } else {
            symbol + 1
        };
        kani::assert(
            trie.next_node(node, symbol) == Some(expected),
            "Every completed transition in these four binary tries reaches the longest stored prefix that is a suffix after consuming the next symbol",
        );
        kani::cover!(node == 0);
        kani::cover!(node == 4);
    }

    #[kani::proof]
    #[kani::unwind(7)]
    fn proof_failure_binary_00_11() {
        check_failure_two_binary_branches::<0, 1>();
    }

    #[kani::proof]
    #[kani::unwind(7)]
    fn proof_failure_binary_00_10() {
        check_failure_two_binary_branches::<0, 0>();
    }

    #[kani::proof]
    #[kani::unwind(7)]
    fn proof_failure_binary_01_10() {
        check_failure_two_binary_branches::<1, 0>();
    }

    #[kani::proof]
    #[kani::unwind(7)]
    fn proof_failure_binary_01_11() {
        check_failure_two_binary_branches::<1, 1>();
    }

    #[kani::proof]
    #[kani::unwind(7)]
    fn proof_failure_composition_order() {
        use crate::algebra::{Associative, Magma, Unital};

        enum Composition {}
        impl Magma for Composition {
            // Truth tables of all functions from bool to bool.
            type T = (bool, bool);
            fn operate(x: &Self::T, y: &Self::T) -> Self::T {
                (if y.0 { x.1 } else { x.0 }, if y.1 { x.1 } else { x.0 })
            }
        }
        impl Associative for Composition {}
        impl Unital for Composition {
            fn unit() -> Self::T {
                (false, true)
            }
        }

        // Prefixes of 01 and 10. Failure links are 3 -> 2 -> 0 and 4 -> 1 -> 0.
        let mut trie = Trie::with_capacity(2, 4);
        trie.insert_once_at(0, 0);
        trie.insert_once_at(0, 1);
        trie.insert_once_at(1, 1);
        trie.insert_once_at(2, 0);
        let original: [(bool, bool); 5] = kani::any();
        let mut labels = original;
        trie.build_failure::<Composition>(&mut labels);
        let input: bool = kani::any();
        let root = if input { original[0].1 } else { original[0].0 };
        let first = if root { original[1].1 } else { original[1].0 };
        let second = if root { original[2].1 } else { original[2].0 };
        let expected = [
            root,
            first,
            second,
            if second { original[3].1 } else { original[3].0 },
            if first { original[4].1 } else { original[4].0 },
        ];
        for node in 0..5 {
            let actual = if input {
                labels[node].1
            } else {
                labels[node].0
            };
            kani::assert(
                actual == expected[node],
                "For the trie of 01 and 10 and every assignment of bool-to-bool functions, failure aggregation composes the node with its suffix ancestors in decreasing suffix-length order; this monoid is noncommutative",
            );
        }
        kani::cover!(original[0] == (false, false) && original[1] == (true, false));
    }

    #[kani::proof]
    #[kani::unwind(7)]
    fn proof_failure_unary_chain() {
        use crate::algebra::BitOrOperation;

        let mut trie = Trie::with_capacity(1, 4);
        for i in 0..4 {
            trie.insert_once_at(i, 0);
        }
        let original: [u8; 5] = kani::any();
        let mut labels = original;
        trie.build_failure::<BitOrOperation<u8>>(&mut labels);
        let mut expected = 0;
        for node in 0..5 {
            expected |= original[node];
            kani::assert(
                labels[node] == expected,
                "For the unary trie of depths zero through four and arbitrary u8 labels, each aggregated label contains exactly all prefix labels through its depth, including the full chain of proper suffixes",
            );
            kani::assert(
                trie.next_node(node, 0) == Some((node + 1).min(4)),
                "Every unary transition advances to the next depth or stays at the longest stored prefix",
            );
        }
    }

    fn check_failure_root_alphabet<const ALPHABET: usize>() {
        use crate::algebra::BitOrOperation;

        let mut trie = Trie::new(ALPHABET);
        let original: u8 = kani::any();
        let mut labels = [original];
        trie.build_failure::<BitOrOperation<u8>>(&mut labels);
        kani::assert(
            labels[0] == original && trie.node_size() == 1,
            "Failure construction for a root-only trie preserves its label and size for alphabet sizes zero through four",
        );
        for symbol in 0..ALPHABET {
            kani::assert(
                trie.next_node(0, symbol) == Some(0),
                "Every symbol of a root-only trie becomes a self-loop",
            );
        }
    }

    #[kani::proof]
    #[kani::unwind(6)]
    fn proof_failure_root_alphabets() {
        check_failure_root_alphabet::<0>();
        check_failure_root_alphabet::<1>();
        check_failure_root_alphabet::<2>();
        check_failure_root_alphabet::<3>();
        check_failure_root_alphabet::<4>();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::algebra::BitOrOperation;
    use crate::tools::{
        Xorshift,
        testutil::{exhaustive_sequences, sequence_cases},
    };
    use std::collections::HashMap;

    #[test]
    fn test_failure_links() {
        let mut rng = Xorshift::default();
        for s in exhaustive_sequences(0..4, 0..=7).chain(sequence_cases(&mut rng, 0..=3, 0..=63)) {
            let mut ac = Trie::new(3);
            let mut ids = HashMap::from([(&s[..0], 0)]);
            for word in s.split(|&x| x == 3) {
                for j in 1..=word.len() {
                    let id = ids.len();
                    ids.entry(&word[..j]).or_insert(id);
                }
                assert_eq!(ac.insert(word.iter().copied()).last(), Some(&ids[word]));
            }
            assert_eq!(ac.node_size(), ids.len());
            let (parents, links) = ac.clone().into_links();
            let edges = ac.edges();
            let mut flags: Vec<_> = (0..ids.len()).map(|i| 1u64 << i).collect();
            assert_eq!(links, ac.build_failure::<BitOrOperation<u64>>(&mut flags));
            assert_eq!(ac.edges(), edges);
            assert_eq!(links.len(), ids.len());
            assert_eq!(links[0], 0);
            for (&w, &id) in &ids {
                let mut flag = 0;
                for i in 0..=w.len() {
                    if let Some(&suffix) = ids.get(&w[i..]) {
                        flag |= 1 << suffix;
                    }
                }
                assert_eq!(flags[id], flag);
                for c in 0..3 {
                    let mut next = w.to_vec();
                    next.push(c);
                    let expected = (0..=next.len()).find_map(|j| ids.get(&next[j..])).copied();
                    assert_eq!(ac.next_node(id, c), expected);
                }
                if let Some((_, prefix)) = w.split_last() {
                    assert_eq!(parents[id] as usize, ids[prefix]);
                    let expected = (1..=w.len()).find_map(|j| ids.get(&w[j..])).unwrap();
                    assert_eq!(links[id] as usize, *expected);
                }
            }
        }
    }
}
