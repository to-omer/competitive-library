use super::{UndirectedEdgeListGraph, packed_neighbors::NeighborBlocks, prefetch_block};
use std::collections::HashSet;

/// A rooted tree with one bag per vertex, indexed by the vertex eliminated there.
#[derive(Clone, Debug)]
pub struct TreeDecompositionWidth2 {
    order: Vec<u32>,
    bags: Vec<[u32; 4]>,
}

impl TreeDecompositionWidth2 {
    /// Bag indices in child-before-parent order.
    pub fn order(&self) -> &[u32] {
        &self.order
    }

    /// The eliminated vertex followed by the vertices shared with its parent.
    pub fn bag(&self, v: usize) -> &[u32] {
        let bag = &self.bags[v];
        let n = self.order.len() as u32;
        &bag[..1 + (bag[1] != n) as usize + (bag[2] != n) as usize]
    }

    pub fn parent(&self, v: usize) -> Option<usize> {
        let [_, a, b, _] = self.bags[v];
        let n = self.order.len() as u32;
        let parent = if a == n {
            *self.order.last()?
        } else if b == n || self.bags[a as usize][1..3].contains(&b) {
            a
        } else {
            b
        };
        (parent as usize != v).then_some(parent as usize)
    }
}

impl UndirectedEdgeListGraph {
    /// Returns a tree decomposition of width at most two of a simple graph,
    /// or `None` if its treewidth is larger. Expected O(n + m) time.
    pub fn tree_decomposition_width_2(&self) -> Option<TreeDecompositionWidth2> {
        let n = self.vertices_size() as u32;
        if self.edges_size() > (2 * self.vertices_size()).saturating_sub(3) {
            return None;
        }
        // Short rows are padded with n. A long row holds its degree, block end,
        // XOR of live neighbors and tag: n+1, or n+2 once indexed. Eliminated rows
        // end in MAX.
        let mut rows = vec![[n; 4]; n as usize];
        let mut history = History {
            list: NeighborBlocks::new(0, 0),
            index: HashSet::new(),
        };
        for &(u, v) in self.edges() {
            for (x, y) in [(u, v as u32), (v, u as u32)] {
                let row = &mut rows[x];
                if row[3] == n {
                    *row = [y, row[0], row[1], row[2]];
                } else {
                    if row[3] < n {
                        let old = *row;
                        *row = [0, 0, 0, n + 1];
                        for z in old {
                            history.push(row, z);
                        }
                    }
                    history.push(row, y);
                }
            }
        }
        let mut order = Vec::with_capacity(n as usize);
        for (i, row) in rows.iter().enumerate() {
            if row[2] == n && row[3] == n {
                order.push(i as u32);
            }
        }
        let mut head = 0;
        while head < order.len() {
            if let Some(&w) = order.get(head + 16) {
                let [a, b, ..] = rows[w as usize];
                for x in [a, b] {
                    if let Some(row) = rows.get(x as usize) {
                        prefetch_block(row);
                    }
                }
            }
            let v = order[head];
            head += 1;
            let [a, b, ..] = rows[v as usize];
            rows[v as usize] = [v, a, b, u32::MAX];
            if a == n {
                continue;
            }
            if b == n {
                history.update(&mut rows, &mut order, a, v, n);
                continue;
            }
            let adjacent = history.adjacent(&mut rows, a, b);
            for (u, w) in [(a, b), (b, a)] {
                history.update(&mut rows, &mut order, u, v, if adjacent { n } else { w });
            }
        }
        (order.len() == n as usize).then_some(TreeDecompositionWidth2 { order, bags: rows })
    }
}

struct History {
    list: NeighborBlocks,
    index: HashSet<(u32, u32)>,
}

impl History {
    fn push(&mut self, row: &mut [u32; 4], v: u32) {
        self.list.push(&mut row[1], v);
        row[0] += 1;
        row[2] ^= v;
    }

    fn adjacent(&mut self, rows: &mut [[u32; 4]], a: u32, b: u32) -> bool {
        let n = rows.len() as u32;
        let left = rows[a as usize];
        let right = rows[b as usize];
        if left[3] <= n {
            return left.contains(&b);
        }
        if right[3] <= n {
            return right.contains(&a);
        }
        let (a, b) = if left[0] < right[0] { (a, b) } else { (b, a) };
        let row = rows[a as usize];
        if row[3] == n + 1 {
            // An edge between live vertices is never removed. Index a long
            // history only once, after a bounded scan failed to decide.
            let mut tail = row[1];
            for _ in 0..2 {
                let block = self.list.block(&mut tail);
                if block.contains(&b) {
                    return true;
                }
                if tail == 0 {
                    return false;
                }
            }
            let mut tail = row[1];
            while tail != 0 {
                for &x in self.list.block(&mut tail) {
                    if (n + 1..=n + 2).contains(&rows[x as usize][3]) {
                        self.index.insert((a, x));
                    }
                }
            }
            rows[a as usize][3] += 1;
        }
        self.index.contains(&(a, b))
    }

    fn update(&mut self, rows: &mut [[u32; 4]], order: &mut Vec<u32>, u: u32, old: u32, new: u32) {
        let n = rows.len() as u32;
        let row = &mut rows[u as usize];
        if row[3] > n {
            row[0] -= 1;
            row[2] ^= old;
            if new != n {
                self.push(row, new);
                if row[3] == n + 2 {
                    self.index.insert((u, new));
                }
            } else if row[0] == 2 {
                // Only one live neighbor has to be found in the history.
                let mut tail = row[1];
                let xor = row[2];
                loop {
                    let x = self.list.next(&mut tail).unwrap();
                    if rows[x as usize][3] != u32::MAX {
                        rows[u as usize] = [x, x ^ xor, n, n];
                        order.push(u);
                        break;
                    }
                }
            }
        } else {
            let i = (row[1] == old) as usize
                + 2 * (row[2] == old) as usize
                + 3 * (row[3] == old) as usize;
            if new != n {
                row[i] = new;
            } else {
                let last = (row[1] != n) as usize + (row[2] != n) as usize + (row[3] != n) as usize;
                row[i] = row[last];
                row[last] = n;
                if last == 2 {
                    order.push(u);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::{Xorshift, testutil::simple_graphs};

    fn check(n: usize, edges: Vec<(usize, usize)>) {
        let mut adj = vec![0u128; n];
        for &(u, v) in &edges {
            adj[u] |= 1 << v;
            adj[v] |= 1 << u;
        }
        let mut remaining = u128::MAX.unbounded_shr(128 - n as u32);
        while let Some(v) =
            (0..n).find(|&v| remaining >> v & 1 != 0 && (adj[v] & remaining).count_ones() <= 2)
        {
            remaining ^= 1 << v;
            let row = adj[v] & remaining;
            for (u, neighbors) in adj.iter_mut().enumerate() {
                if row >> u & 1 != 0 {
                    *neighbors |= row ^ (1 << u);
                }
            }
        }
        let graph = UndirectedEdgeListGraph::from_edges(n, edges);
        let tree = graph.tree_decomposition_width_2();
        assert_eq!(tree.is_some(), remaining == 0);
        let Some(tree) = tree else { return };
        let mut seen = vec![false; n];
        assert_eq!(tree.order().len(), n);
        for &v in tree.order() {
            let v = v as usize;
            let bag = tree.bag(v);
            assert_eq!(bag[0] as usize, v);
            assert!(bag.len() <= 3);
            for (i, &u) in bag.iter().enumerate() {
                assert!(!seen[u as usize] && !bag[..i].contains(&u));
            }
            seen[v] = true;
            if let Some(p) = tree.parent(v) {
                assert!(!seen[p]);
                assert!(bag[1..].iter().all(|u| tree.bag(p).contains(u)));
            } else {
                assert_eq!(tree.order().last(), Some(&(v as u32)));
                assert_eq!(bag.len(), 1);
            }
        }
        for &(u, v) in graph.edges() {
            assert!(tree.bag(u).contains(&(v as u32)) || tree.bag(v).contains(&(u as u32)));
        }
    }

    #[test]
    fn tree_decomposition_width_2() {
        for n in 0..=6 {
            for edges in simple_graphs(n) {
                check(n, edges);
            }
        }
        let mut rng = Xorshift::default();
        for n in 7..=128 {
            check(n, (2..n).flat_map(|v| [(0, v), (1, v)]).collect());
            for _ in 0..n {
                let mut edges = vec![(0, 1)];
                for v in 2..n {
                    let (a, b) = edges[rng.random(0..edges.len())];
                    edges.extend([(v, a), (v, b)]);
                }
                rng.shuffle(&mut edges);
                edges.truncate(rng.random(n..=edges.len()));
                let (u, v) = (rng.random(0..n), rng.random(0..n));
                if u < v && !edges.contains(&(u, v)) && !edges.contains(&(v, u)) {
                    edges.push((u, v));
                }
                check(n, edges);
            }
        }
    }
}
