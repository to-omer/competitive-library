use std::collections::HashMap;
use std::ops::Range;

/// State 0 is the root.
#[derive(Debug)]
pub struct SuffixAutomaton {
    // The original prefix states are numbered by length. Only clones
    // and states appended after construction need (length, end position).
    prefixes: usize,
    other: Vec<(u32, u32)>,
    last: usize,
    count: usize,
    alphabet: Alphabet,
    width: usize,
    states: Vec<u32>,
    branches: Vec<u32>,
    sparse: Vec<Edges>,
}

impl Default for SuffixAutomaton {
    fn default() -> Self {
        Self::from_bytes(&[])
    }
}

impl SuffixAutomaton {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn from_bytes(s: &[u8]) -> Self {
        let mut alphabet = Alphabet::new();
        for &c in s {
            alphabet.rank[c as usize] = 0;
        }
        for (c, r) in alphabet.rank[..256].iter_mut().enumerate() {
            if *r == 0 {
                *r = alphabet.symbols.len() as u16;
                alphabet.symbols.push(c);
            }
        }
        let width = alphabet.symbols.len();
        let width = if width <= 4 {
            width.next_power_of_two().max(2)
        } else {
            width
        };
        let n = s.len();
        let mut sa = Self {
            prefixes: n,
            other: Vec::with_capacity(n),
            last: 0,
            count: 0,
            alphabet,
            width,
            states: Vec::with_capacity((2 * n + 1) * Self::stride(width)),
            branches: Vec::with_capacity(if width > 4 { n * width / 2 } else { 0 }),
            sparse: Vec::new(),
        };
        sa.states.resize((n + 1) * Self::stride(width), 0);
        match width {
            1..=2 => sa.build::<2>(s),
            3..=4 => sa.build::<4>(s),
            _ => sa.build::<0>(s),
        }
        sa
    }

    pub fn state_size(&self) -> usize {
        self.prefixes + 1 + self.other.len()
    }

    pub fn transitions(&self, state: usize) -> impl Iterator<Item = (usize, usize)> + '_ {
        let (packed, row): (&[u32], &[u32]) = if self.width <= 4 {
            let start = (self.width + 1) * state + 1;
            (&[], &self.states[start..start + self.width])
        } else {
            let r = &self.states.as_chunks::<3>().0[state];
            if r[1] >= Self::ROW {
                let start = r[2] as usize;
                (&[], &self.branches[start..=start + r[1] as u8 as usize])
            } else {
                (&r[1..], &[])
            }
        };
        let small = packed
            .iter()
            .filter(|&&x| x != 0)
            .map(|&x| (self.alphabet.symbols[x as u8 as usize], (x >> 8) as usize));
        let row = row
            .iter()
            .zip(&self.alphabet.symbols)
            .filter(|&(&v, _)| v != 0)
            .map(|(&v, &c)| (c, v as usize));
        let (one, many) = match self.sparse.get(state) {
            Some(Edges::One(c, v)) => (Some((*c, *v as usize)), None),
            Some(Edges::Many(map)) => (None, Some(map.iter())),
            _ => (None, None),
        };
        small
            .chain(row)
            .chain(one)
            .chain(many.into_iter().flatten().map(|(&c, &v)| (c, v as usize)))
    }

    pub fn transition(&self, state: usize, c: usize) -> Option<usize> {
        let key = self.alphabet.key(c);
        let target = self.next(state, c, key);
        (target != 0).then_some(target)
    }

    pub fn length(&self, state: usize) -> usize {
        self.metadata(state).0
    }

    /// The root has no suffix link and returns usize::MAX.
    pub fn link(&self, state: usize) -> usize {
        if state == 0 {
            usize::MAX
        } else {
            self.states[state * Self::stride(self.width)] as usize
        }
    }

    pub fn contains(&self, pattern: &[usize]) -> bool {
        pattern
            .iter()
            .try_fold(0, |v, &c| self.transition(v, c))
            .is_some()
    }

    pub fn number_of_substrings(&self) -> usize {
        self.count
    }

    /// Returns matching ranges in the indexed text and in the argument.
    pub fn longest_common_substring<I>(&self, text: I) -> (Range<usize>, Range<usize>)
    where
        I: IntoIterator<Item = usize>,
    {
        let (mut v, mut len) = (0, 0);
        let (mut a, mut b, mut best) = (0, 0, 0);
        for (i, c) in text.into_iter().enumerate() {
            let key = self.alphabet.key(c);
            loop {
                let next = self.next(v, c, key);
                if next != 0 {
                    v = next;
                    len += 1;
                    break;
                }
                if v == 0 {
                    break;
                }
                v = self.link(v);
                len = self.length(v);
            }
            if len > best {
                a = self.metadata(v).1;
                b = i + 1;
                best = len;
            }
        }
        (a - best..a, b - best..b)
    }

    pub fn push(&mut self, c: usize) {
        let mut key = self.alphabet.key(c);
        if key == 256 && self.alphabet.symbols.len() < 256 {
            key = self.register(c);
        }
        let end = self.length(self.last) + 1;
        let cur = self.state_size();
        self.other.push((end as u32, end as u32));
        if self.width == 4 {
            self.states.extend([0; 5]);
        } else {
            self.states.extend([0; 3]);
        }
        if key == 256 {
            self.extend_one::<true, 1>(cur, end, c);
        } else {
            self.extend_one::<true, 0>(cur, end, key);
        }
    }

    const ROW: u32 = 0xffff_ff00;

    fn register(&mut self, c: usize) -> usize {
        let k = self.alphabet.symbols.len();
        if k == self.width {
            self.width = (k * 2).min(256);
            if k <= 4 {
                let old = std::mem::take(&mut self.states);
                let stride = Self::stride(self.width);
                self.states.resize(self.state_size() * stride, 0);
                for (v, row) in old.chunks_exact(k + 1).enumerate() {
                    self.states[v * stride] = row[0];
                    for (i, &u) in row[1..].iter().enumerate() {
                        if u != 0 {
                            self.set::<true, 0>(v, i, u as usize);
                        }
                    }
                }
            }
        }
        self.alphabet.insert(c)
    }

    fn build<const W: usize>(&mut self, s: &[u8]) {
        for (i, &c) in s.iter().enumerate() {
            self.extend_one::<false, W>(i + 1, i + 1, self.alphabet.rank[c as usize] as usize);
        }
    }

    fn next(&self, v: usize, c: usize, key: usize) -> usize {
        if key == 256 {
            self.get::<true, 1>(v, c)
        } else {
            self.get::<true, 0>(v, key)
        }
    }

    fn metadata(&self, v: usize) -> (usize, usize) {
        if v <= self.prefixes {
            (v, v)
        } else {
            let (len, pos) = self.other[v - self.prefixes - 1];
            (len as usize, pos as usize)
        }
    }

    // Slot zero holds the suffix link. Wider alphabets use two slots
    // for (target << 8 | label). A third edge or a large target promotes
    // the state to a row whose marker stores the last allocated column.
    // Widen a promoted row only when a new edge needs the extra space.
    fn stride(width: usize) -> usize {
        if width <= 4 { width + 1 } else { 3 }
    }

    // W selects packed rows (0), sparse edges (1), or a fixed row width (2 or 4).
    fn dense_width<const APPEND: bool, const W: usize>(&self) -> usize {
        if !APPEND {
            W
        } else if self.width <= 4 {
            self.width
        } else {
            0
        }
    }

    fn get<const APPEND: bool, const W: usize>(&self, v: usize, c: usize) -> usize {
        if W == 1 {
            return self.sparse.get(v).map_or(0, |r| r.get(c));
        }
        let w = self.dense_width::<APPEND, W>();
        if w != 0 {
            return self.states[v * (w + 1) + 1 + c] as usize;
        }
        let row = &self.states.as_chunks::<3>().0[v];
        if row[1] >= Self::ROW {
            if APPEND && c > row[1] as u8 as usize {
                0
            } else {
                self.branches[row[2] as usize + c] as usize
            }
        } else if row[1] as u8 == c as u8 {
            (row[1] >> 8) as usize
        } else if row[2] as u8 == c as u8 {
            (row[2] >> 8) as usize
        } else {
            0
        }
    }

    fn set<const APPEND: bool, const W: usize>(&mut self, v: usize, c: usize, to: usize) {
        let w = self.dense_width::<APPEND, W>();
        if W == 1 {
            if self.sparse.len() <= v {
                self.sparse.resize(v + 1, Edges::Empty);
            }
            self.sparse[v].set(c, to as u32);
        } else if w != 0 {
            self.states[v * (w + 1) + 1 + c] = to as u32;
        } else {
            let row = &mut self.states.as_chunks_mut::<3>().0[v];
            if row[1] >= Self::ROW {
                if APPEND && c > row[1] as u8 as usize {
                    let base = self.branches.len();
                    let index = row[2] as usize;
                    self.branches
                        .extend_from_within(index..=index + row[1] as u8 as usize);
                    self.branches.resize(base + self.width, 0);
                    row[1] = Self::ROW | (self.width - 1) as u32;
                    row[2] = base as u32;
                }
                self.branches[row[2] as usize + c] = to as u32;
            } else if to < (Self::ROW >> 8) as usize && (row[1] == 0 || row[1] as u8 == c as u8) {
                row[1] = ((to as u32) << 8) | c as u32;
            } else if to < (Self::ROW >> 8) as usize && (row[2] == 0 || row[2] as u8 == c as u8) {
                row[2] = ((to as u32) << 8) | c as u32;
            } else {
                let base = self.branches.len();
                self.branches.resize(base + self.width, 0);
                for &x in &row[1..] {
                    if x != 0 {
                        self.branches[base + x as u8 as usize] = x >> 8;
                    }
                }
                self.branches[base + c] = to as u32;
                row[1] = Self::ROW | (self.width - 1) as u32;
                row[2] = base as u32;
            }
        }
    }

    fn extend_one<const APPEND: bool, const W: usize>(&mut self, cur: usize, end: usize, c: usize) {
        let dense = self.dense_width::<APPEND, W>();
        let stride = dense.max(2) + 1;
        let mut p = self.last;
        self.last = cur;
        // The last prefix has no outgoing edge yet.
        if APPEND {
            self.set::<APPEND, W>(p, c, cur);
        } else if W != 0 {
            self.states[p * stride + 1 + c] = cur as u32;
        } else if cur < (Self::ROW >> 8) as usize {
            self.states[p * stride + 1] = ((cur as u32) << 8) | c as u32;
        } else {
            self.set::<false, W>(p, c, cur);
        }
        if p == 0 {
            self.count += end;
            return;
        }
        p = self.states[p * stride] as usize;
        let mut q;
        loop {
            q = self.get::<APPEND, W>(p, c);
            if q != 0 {
                break;
            }
            self.set::<APPEND, W>(p, c, cur);
            if p == 0 {
                self.count += end;
                return;
            }
            p = self.states[p * stride] as usize;
        }
        let len = self.length(p) + 1;
        self.count += end - len;
        let (qlen, pos) = self.metadata(q);
        if len == qlen {
            self.states[cur * stride] = q as u32;
            return;
        }
        let clone = self.state_size();
        self.other.push((len as u32, pos as u32));
        if APPEND && q < self.sparse.len() && !matches!(&self.sparse[q], Edges::Empty) {
            let edges = self.sparse[q].clone();
            self.sparse.resize(clone, Edges::Empty);
            self.sparse.push(edges);
        }
        self.states.extend_from_within(q * stride..(q + 1) * stride);
        if dense == 0 && self.states[q * stride + 1] >= Self::ROW {
            let base = self.states[q * stride + 2] as usize;
            self.states[clone * stride + 2] = self.branches.len() as u32;
            let width = if APPEND {
                self.states[q * stride + 1] as u8 as usize + 1
            } else {
                self.width
            };
            self.branches.extend_from_within(base..base + width);
        }
        self.states[q * stride] = clone as u32;
        self.states[cur * stride] = clone as u32;
        loop {
            self.set::<APPEND, W>(p, c, clone);
            if p == 0 {
                break;
            }
            p = self.states[p * stride] as usize;
            if self.get::<APPEND, W>(p, c) != q {
                break;
            }
        }
    }
}

impl FromIterator<usize> for SuffixAutomaton {
    fn from_iter<I: IntoIterator<Item = usize>>(iter: I) -> Self {
        let mut iter = iter.into_iter();
        let mut codes = Vec::with_capacity(iter.size_hint().0);
        let mut alphabet = Alphabet::new();
        while let Some(c) = iter.next() {
            let mut key = alphabet.key(c);
            if key == 256 {
                if alphabet.symbols.len() == 256 {
                    let mut sa = Self::new();
                    let n = codes.len() + iter.size_hint().0 + 1;
                    sa.sparse.reserve(n);
                    sa.states.reserve(3 * n);
                    sa.other.reserve(n);
                    for code in codes {
                        sa.push(alphabet.symbols[code as usize]);
                    }
                    sa.push(c);
                    for x in iter {
                        sa.push(x);
                    }
                    return sa;
                }
                key = alphabet.insert(c);
            }
            codes.push(key as u8);
        }
        // All codes occur, so from_bytes assigns each code to itself.
        let mut sa = Self::from_bytes(&codes);
        sa.alphabet = alphabet;
        sa
    }
}

impl Extend<usize> for SuffixAutomaton {
    fn extend<T: IntoIterator<Item = usize>>(&mut self, iter: T) {
        if self.last == 0 {
            *self = Self::from_iter(iter);
            return;
        }
        let iter = iter.into_iter();
        let n = iter.size_hint().0;
        self.states.reserve(Self::stride(self.width) * n);
        self.other.reserve(n);
        for c in iter {
            self.push(c);
        }
    }
}

// Codes 0..256 use direct byte slots or one slot per hash bucket.
// Unassigned symbols keep code 256 and use sparse edges once the table fills.
#[derive(Debug)]
struct Alphabet {
    rank: [u16; 512],
    symbols: Vec<usize>,
    collisions: HashMap<usize, u8>,
}

impl Alphabet {
    fn new() -> Self {
        Self {
            rank: [256; 512],
            symbols: Vec::new(),
            collisions: HashMap::new(),
        }
    }

    fn slot(c: usize) -> usize {
        if c < 256 {
            c
        } else {
            256 + ((c as u64).wrapping_mul(0x9e3779b97f4a7c15) >> 56) as usize
        }
    }

    fn key(&self, c: usize) -> usize {
        let r = self.rank[Self::slot(c)] as usize;
        if c < 256 || r == 256 || self.symbols[r] == c {
            r
        } else {
            self.collisions.get(&c).map_or(256, |&r| r as usize)
        }
    }

    fn insert(&mut self, c: usize) -> usize {
        let r = self.symbols.len();
        let slot = &mut self.rank[Self::slot(c)];
        if *slot == 256 {
            *slot = r as u16;
        } else {
            self.collisions.insert(c, r as u8);
        }
        self.symbols.push(c);
        r
    }
}

#[derive(Clone, Debug)]
enum Edges {
    Empty,
    One(usize, u32),
    // Avoid a hash table header in every empty or single-edge state.
    #[allow(clippy::box_collection)]
    Many(Box<HashMap<usize, u32>>),
}

impl Edges {
    fn get(&self, c: usize) -> usize {
        match self {
            Self::One(x, v) if *x == c => *v as usize,
            Self::Many(map) => map.get(&c).copied().unwrap_or(0) as usize,
            _ => 0,
        }
    }

    fn set(&mut self, c: usize, v: u32) {
        match self {
            Self::Empty => *self = Self::One(c, v),
            Self::One(x, u) if *x == c => *u = v,
            Self::One(x, u) => *self = Self::Many(Box::new(HashMap::from([(*x, *u), (c, v)]))),
            Self::Many(map) => {
                map.insert(c, v);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::string::SuffixArray;
    use crate::tools::Xorshift;
    use crate::tools::testutil::{exhaustive_sequences, sequence_cases};
    use std::collections::{BTreeMap, HashSet};

    fn check_edges(sa: &SuffixAutomaton, text: &[usize]) {
        let mut edges = vec![BTreeMap::new(); sa.state_size()];
        for i in 0..text.len() {
            let mut v = 0;
            for &x in &text[i..] {
                let u = sa.transition(v, x).unwrap();
                edges[v].insert(x, u);
                v = u;
            }
        }
        for (v, expected) in edges.into_iter().enumerate() {
            assert_eq!(sa.transitions(v).collect::<BTreeMap<_, _>>(), expected);
            if v > 0 {
                assert!(sa.length(sa.link(v)) < sa.length(v));
            }
        }
    }

    #[test]
    fn test_suffix_automaton() {
        let mut rng = Xorshift::default();
        for s in sequence_cases(&mut rng, 0..=9, 0..=512) {
            let n = s.len();
            let sa = SuffixAutomaton::from_iter(s.iter().cloned());
            let mut len = vec![0; sa.state_size()];

            for i in 0..n {
                let mut state = 0;
                for (j, &c) in s[i..].iter().enumerate() {
                    state = sa.transition(state, c).unwrap();
                    len[state] = len[state].max(j + 1);
                }
            }
            for (state, &len) in len.iter().enumerate() {
                assert_eq!(sa.length(state), len);
            }
            for state in 1..sa.state_size() {
                assert_ne!(sa.link(state), !0);
            }
        }
    }

    #[test]
    fn test_number_of_substrings() {
        let mut rng = Xorshift::default();
        for s in sequence_cases(&mut rng, 0..=9, 0..=192) {
            let n = s.len();
            let sa = SuffixAutomaton::from_iter(s.iter().cloned());
            let mut substrings = HashSet::new();
            for i in 0..n {
                for j in i + 1..=n {
                    substrings.insert(&s[i..j]);
                }
            }
            assert_eq!(sa.number_of_substrings(), substrings.len());
        }
    }

    #[test]
    fn test_contains() {
        for s in exhaustive_sequences([0, usize::MAX], 0..=10) {
            let sa = SuffixAutomaton::from_iter(s.iter().copied());
            for pat in exhaustive_sequences([0, usize::MAX], 0..=6) {
                assert_eq!(
                    sa.contains(&pat),
                    (0..=s.len()).any(|i| s[i..].starts_with(&pat))
                );
            }
        }
    }

    #[test]
    fn test_append() {
        let mut rng = Xorshift::default();
        for sigma in [1u16, 2, 4, 8, 9, 16, 64, 256] {
            let s: Vec<_> = rng
                .random_iter(0..sigma)
                .take(96)
                .map(|x| x as u8)
                .collect();
            let mut sa = SuffixAutomaton::from_bytes(&s);
            let mut text: Vec<_> = s.into_iter().map(usize::from).collect();
            for c in [
                usize::MAX,
                0,
                1,
                255,
                1,
                usize::MAX,
                255,
                1,
                0,
                0,
                256,
                255,
                1,
                usize::MAX,
            ] {
                sa.push(c);
                text.push(c);
                let mut expected = HashSet::new();
                for i in 0..text.len() {
                    assert!(sa.contains(&text[i..]));
                    for j in i + 1..=text.len() {
                        expected.insert(&text[i..j]);
                    }
                }
                assert_eq!(sa.number_of_substrings(), expected.len());
            }
            check_edges(&sa, &text);
        }
    }

    #[test]
    fn test_large_transition() {
        // 0xffffff << 8 | 255 would read as a promoted row.
        for (first, second) in [(0xfffffe, 0xffffff), (0xffffff, 0xfffffe)] {
            let mut sa = SuffixAutomaton::from_bytes(&(0..=255).collect::<Vec<_>>());
            let v = sa.last;
            sa.set::<true, 0>(v, 255, first);
            assert_eq!(sa.transition(v, 255), Some(first));
            sa.set::<true, 0>(v, 0, second);
            assert_eq!(sa.transition(v, 255), Some(first));
            assert_eq!(sa.transition(v, 0), Some(second));
        }
    }

    #[test]
    fn test_wide_alphabet() {
        let mut rng = Xorshift::default();
        for n in [255, 256, 257, 512] {
            let mut text: Vec<_> = (0..n).map(|i| usize::MAX - (i << 8)).collect();
            text.extend([
                300,
                301,
                302,
                301,
                303,
                301,
                304,
                301,
                302,
                301,
                0,
                301,
                usize::MAX,
            ]);
            text.extend(rng.random_iter(300..320usize).take(256));
            let mut online = SuffixAutomaton::new();
            for &c in &text {
                online.push(c);
            }
            let mut split = SuffixAutomaton::from_iter(text[..n].iter().copied());
            split.extend(text[n..].iter().copied());
            let count = SuffixArray::number_of_substrings(&text);
            for sa in [
                online,
                split,
                SuffixAutomaton::from_iter(text.iter().copied()),
            ] {
                check_edges(&sa, &text);
                assert_eq!(sa.number_of_substrings(), count);
                assert!(!sa.contains(&[usize::MAX - 1]));
                let (a, b) = sa.longest_common_substring(text[n..].iter().copied());
                assert_eq!(&text[a], &text[n..]);
                assert_eq!(b, 0..text.len() - n);
            }
        }
    }
}
