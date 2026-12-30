use super::RootedTree;
use std::ops::Range;

/// Nesting of matching pairs in a balanced sequence of `(` and `)`.
/// Vertex 0 spans the whole sequence. Pairs are numbered from 1 in opening order.
#[derive(Clone, Debug)]
pub struct BracketTree {
    pub tree: RootedTree,
    ranges: Vec<(u32, u32)>,
    vertices: Vec<u32>,
}

impl BracketTree {
    pub fn new(s: &[u8]) -> Self {
        let n = s.len() / 2;
        let mut parents = Vec::with_capacity(n);
        let mut ranges = Vec::with_capacity(n + 1);
        let mut vertices = Vec::with_capacity(s.len());
        ranges.push((0, s.len() as u32));
        let mut v = 0;
        for (i, &c) in s.iter().enumerate() {
            if c == b'(' {
                parents.push(v);
                v = ranges.len();
                ranges.push((i as u32, 0));
                vertices.push(v as u32);
            } else {
                vertices.push(v as u32);
                ranges[v].1 = (i + 1) as u32;
                v = parents[v - 1];
            }
        }
        Self {
            tree: RootedTree::from_ordered_parents(parents),
            ranges,
            vertices,
        }
    }

    /// The pair containing position `i` as its opening or closing bracket.
    pub fn vertex(&self, i: usize) -> usize {
        self.vertices[i] as usize
    }

    /// Includes both brackets.
    pub fn range(&self, v: usize) -> Range<usize> {
        let (l, r) = self.ranges[v];
        l as usize..r as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::testutil::exhaustive_sequences;

    #[test]
    fn bracket_tree() {
        for s in (0..=9).flat_map(|n| exhaustive_sequences(*b"()", 2 * n..=2 * n)) {
            let mut height = vec![0];
            for &c in &s {
                height.push(height.last().unwrap() + if c == b'(' { 1 } else { -1 });
            }
            if height[s.len()] != 0 || height.iter().any(|&h| h < 0) {
                continue;
            }
            let tree = BracketTree::new(&s);
            let parents = tree.tree.parents();
            let mut ranges = vec![(0, s.len())];
            for l in (0..s.len()).filter(|&l| s[l] == b'(') {
                let r = (l + 1..).find(|&r| height[r] == height[l]).unwrap();
                let v = ranges.len();
                assert_eq!(tree.vertex(l), v);
                assert_eq!(tree.vertex(r - 1), v);
                assert_eq!(
                    Some(parents[v]),
                    ranges.iter().rposition(|&(_, end)| r <= end)
                );
                ranges.push((l, r));
            }
            assert_eq!(parents.len(), ranges.len());
            assert_eq!(tree.tree.root(), 0);
            for (v, (l, r)) in ranges.into_iter().enumerate() {
                assert_eq!(tree.range(v), l..r);
            }
        }
    }
}
