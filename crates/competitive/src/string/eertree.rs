use std::collections::{BTreeMap, VecDeque};

/// Nodes 0 and 1 are the odd and even roots. The others are the distinct palindromes.
#[derive(Clone, Debug)]
pub struct Eertree<T> {
    nodes: Vec<Node<T>>,
    suffixes: Vec<u32>,
}

#[derive(Clone, Debug)]
pub struct PalindromeDeque<T> {
    nodes: Vec<Node<T>>,
    branches: Vec<BTreeMap<T, u32>>,
    counts: Vec<usize>,
    distinct: usize,
    text: VecDeque<Entry<T>>,
}

#[derive(Clone, Debug)]
struct Node<T> {
    len: u32,
    link: u32,
    parent: u32,
    // A positive ID names the only child, a negative one encodes !branch.
    child: i32,
    series: u32,
    symbol: Option<T>,
}

#[derive(Clone, Debug)]
struct Entry<T> {
    value: T,
    // A surface is maximal both at its start and at its end.
    surface: [u32; 2],
}

impl<T> Eertree<T> {
    pub fn new(s: &[T]) -> Self
    where
        T: Ord + Clone,
    {
        let mut nodes = roots(s.len());
        let mut branches = Vec::new();
        let mut suffixes = Vec::with_capacity(s.len());
        let mut v = 1;
        for (i, x) in s.iter().enumerate() {
            v = extend(&mut nodes, &mut branches, v, x, |k| {
                k < i && s[i - 1 - k] == *x
            });
            suffixes.push(v);
        }
        Self { nodes, suffixes }
    }

    pub fn node_size(&self) -> usize {
        self.nodes.len()
    }

    pub fn parent(&self, v: usize) -> usize {
        self.nodes[v].parent as usize
    }

    pub fn link(&self, v: usize) -> usize {
        self.nodes[v].link as usize
    }

    /// The odd and even roots return u32::MAX and 0.
    pub fn length(&self, v: usize) -> usize {
        self.nodes[v].len as usize
    }

    /// Entry i is the node of the longest palindromic suffix of s[..=i].
    pub fn suffixes(&self) -> &[u32] {
        &self.suffixes
    }
}

impl<T> Default for PalindromeDeque<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> PalindromeDeque<T> {
    pub fn new() -> Self {
        Self::with_capacity(0)
    }

    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            nodes: roots(capacity),
            branches: Vec::new(),
            counts: vec![0; 2],
            distinct: 0,
            text: VecDeque::with_capacity(capacity),
        }
    }

    pub fn len(&self) -> usize {
        self.text.len()
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    pub fn front(&self) -> Option<&T> {
        self.text.front().map(|entry| &entry.value)
    }

    pub fn back(&self) -> Option<&T> {
        self.text.back().map(|entry| &entry.value)
    }

    pub fn distinct_count(&self) -> usize {
        self.distinct
    }

    pub fn longest_prefix(&self) -> usize {
        self.nodes[self.outer(0) as usize].len as usize
    }

    pub fn longest_suffix(&self) -> usize {
        self.nodes[self.outer(1) as usize].len as usize
    }

    pub fn push_front(&mut self, x: T)
    where
        T: Ord + Clone,
    {
        self.push(0, x);
    }

    pub fn push_back(&mut self, x: T)
    where
        T: Ord + Clone,
    {
        self.push(1, x);
    }

    pub fn pop_front(&mut self) -> Option<T> {
        self.pop(0)
    }

    pub fn pop_back(&mut self) -> Option<T> {
        self.pop(1)
    }

    fn outer(&self, side: usize) -> u32 {
        if self.is_empty() {
            1
        } else {
            self.text[side * (self.len() - 1)].surface[side]
        }
    }

    fn push(&mut self, side: usize, x: T)
    where
        T: Ord + Clone,
    {
        let n = self.len();
        let at = |k| if side == 0 { k } else { n - 1 - k };
        let last = self.outer(side);
        let v = extend(&mut self.nodes, &mut self.branches, last, &x, |k| {
            k < n && self.text[at(k)].value == x
        });
        if self.counts.len() < self.nodes.len() {
            self.counts.push(0);
        }
        let count = &mut self.counts[v as usize];
        self.distinct += usize::from(*count == 0);
        *count += 1;
        let len = self.nodes[v as usize].len as usize;
        let mut surface = [v; 2];
        if len > 1 {
            let end = at(len - 2);
            let old = self.text[end].surface[1 - side];
            if old != 0 {
                self.text[at(len - 1 - self.nodes[old as usize].len as usize)].surface[side] = 0;
            }
            self.text[end].surface[1 - side] = v;
            surface[1 - side] = 0;
        }
        let entry = Entry { value: x, surface };
        if side == 0 {
            self.text.push_front(entry);
        } else {
            self.text.push_back(entry);
        }
    }

    fn pop(&mut self, side: usize) -> Option<T> {
        let entry = if side == 0 {
            self.text.pop_front()?
        } else {
            self.text.pop_back()?
        };
        let v = entry.surface[side] as usize;
        self.counts[v] -= 1;
        self.distinct -= usize::from(self.counts[v] == 0);
        let len = self.nodes[v].len as usize;
        if len > 1 {
            let n = self.len();
            let at = |k| if side == 0 { k } else { n - 1 - k };
            let w = self.nodes[v].link;
            let start = at(len - 1 - self.nodes[w as usize].len as usize);
            let end = at(len - 2);
            self.text[end].surface[1 - side] = 0;
            if self.text[start].surface[side] == 0 {
                self.text[start].surface[side] = w;
                self.text[end].surface[1 - side] = w;
            }
        }
        Some(entry.value)
    }
}

fn roots<T>(capacity: usize) -> Vec<Node<T>> {
    let mut nodes = Vec::with_capacity(capacity + 2);
    for len in [u32::MAX, 0] {
        nodes.push(Node {
            len,
            link: 0,
            parent: 0,
            child: 0,
            series: 0,
            symbol: None,
        });
    }
    nodes
}

fn extend<T>(
    nodes: &mut Vec<Node<T>>,
    branches: &mut Vec<BTreeMap<T, u32>>,
    last: u32,
    x: &T,
    fits: impl Fn(usize) -> bool,
) -> u32
where
    T: Ord + Clone,
{
    let find = |mut v: u32| {
        while v != 0 && !fits(nodes[v as usize].len as usize) {
            let node = &nodes[v as usize];
            v = node.link;
            // Within a series of equal periods, all shorter suffixes
            // have the same preceding symbol.
            if v != node.series && !fits(nodes[v as usize].len as usize) {
                v = node.series;
            }
        }
        v
    };
    let child = |v: u32| {
        let u = nodes[v as usize].child;
        if u < 0 {
            branches[!u as usize].get(x).copied().unwrap_or(0)
        } else if u > 0 && nodes[u as usize].symbol.as_ref() == Some(x) {
            u as u32
        } else {
            0
        }
    };
    let parent = find(last);
    let next = child(parent);
    if next != 0 {
        return next;
    }
    let p = &nodes[parent as usize];
    let link = if parent == 0 { 1 } else { child(find(p.link)) };
    let len = p.len.wrapping_add(2);
    let w = &nodes[link as usize];
    let series = if link > 1 && len - w.len == w.len - nodes[w.link as usize].len {
        w.series
    } else {
        link
    };
    let v = nodes.len() as u32;
    let old = p.child;
    if old == 0 {
        nodes[parent as usize].child = v as i32;
    } else {
        let idx = if old > 0 {
            let mut map = BTreeMap::new();
            map.insert(
                nodes[old as usize].symbol.as_ref().unwrap().clone(),
                old as u32,
            );
            let idx = branches.len();
            branches.push(map);
            nodes[parent as usize].child = !(idx as i32);
            idx
        } else {
            !old as usize
        };
        branches[idx].insert(x.clone(), v);
    }
    nodes.push(Node {
        len,
        link,
        parent,
        child: 0,
        series,
        symbol: Some(x.clone()),
    });
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::{
        Xorshift,
        testutil::{exhaustive_sequences, sequence_cases},
    };
    use std::collections::{HashMap, HashSet};

    fn palindrome(s: &[u8]) -> bool {
        s.iter().eq(s.iter().rev())
    }

    #[test]
    fn test_eertree() {
        let mut rng = Xorshift::default();
        for s in
            exhaustive_sequences(0..2, 0..=12).chain(sequence_cases(&mut rng, 0..=u8::MAX, 0..=80))
        {
            let tree = Eertree::new(&s);
            let mut ids = HashMap::from([(&s[..0], 1)]);
            assert_eq!(tree.suffixes().len(), s.len());
            for j in 1..=s.len() {
                let mut suffixes = (0..=j).map(|i| &s[i..j]).filter(|x| palindrome(x));
                let t = suffixes.next().unwrap();
                let next = ids.len() + 1;
                let v = *ids.entry(t).or_insert(next);
                assert_eq!(tree.suffixes()[j - 1] as usize, v);
                assert_eq!(tree.length(v), t.len());
                assert_eq!(tree.link(v), ids[suffixes.next().unwrap()]);
                assert_eq!(
                    tree.parent(v),
                    if t.len() == 1 {
                        0
                    } else {
                        ids[&t[1..t.len() - 1]]
                    }
                );
            }
            assert_eq!(tree.node_size(), ids.len() + 1);
        }
    }

    #[test]
    fn test_palindrome_deque() {
        let mut rng = Xorshift::default();
        for ops in exhaustive_sequences(0..6, 6..=6).chain(sequence_cases(&mut rng, 0..=5, 0..=36))
        {
            let mut d = PalindromeDeque::new();
            let mut s = Vec::new();
            for op in ops {
                match op {
                    0 | 1 => {
                        d.push_front(op);
                        s.insert(0, op);
                    }
                    2 | 3 => {
                        d.push_back(op - 2);
                        s.push(op - 2);
                    }
                    4 => assert_eq!(d.pop_front(), (!s.is_empty()).then(|| s.remove(0))),
                    _ => assert_eq!(d.pop_back(), s.pop()),
                }
                let mut distinct = HashSet::new();
                for i in 0..s.len() {
                    for j in i + 1..=s.len() {
                        if palindrome(&s[i..j]) {
                            distinct.insert(&s[i..j]);
                        }
                    }
                }
                assert_eq!(d.len(), s.len());
                assert_eq!((d.front(), d.back()), (s.first(), s.last()));
                assert_eq!(d.distinct_count(), distinct.len());
                assert_eq!(
                    d.longest_prefix(),
                    (0..=s.len()).rev().find(|&n| palindrome(&s[..n])).unwrap()
                );
                assert_eq!(
                    d.longest_suffix(),
                    (0..=s.len())
                        .rev()
                        .find(|&n| palindrome(&s[s.len() - n..]))
                        .unwrap()
                );
            }
        }
    }
}
