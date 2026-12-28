use super::{UndirectedEdgeListGraph, undirected_dfs::UndirectedDfs};

impl UndirectedEdgeListGraph {
    /// Returns zero-based ranks with s first and t last, or None if none exist such
    /// that all but s have a lower neighbor and all but t have a higher one.
    pub fn st_numbering(&self, s: usize, t: usize) -> Option<Vec<u32>> {
        let n = self.vertices_size();
        if s == t {
            return (n == 1).then(|| vec![0]);
        }
        let mut dfs = UndirectedDfs::new(n, self.edges().copied());
        let mut tree = Vec::with_capacity(n + 1);
        let mut stack = Vec::with_capacity(n);
        // Start with a virtual edge st. Any real edge to s is a back edge.
        dfs.rows[s + 1].1 = 1;
        let mut row = dfs.visit(t as u32 + 1, 0, 2).ok()?;
        tree.extend([(0, 0, 0), (s as u32, 0, 0), (t as u32, 1, 0)]);
        let (mut u, mut low) = (2u32, 2u32);
        loop {
            if let Some(v) = dfs.next(&mut row) {
                let id = tree.len() as u32;
                match dfs.visit(v, tree[u as usize].0 + 1, id) {
                    Ok(child) => {
                        stack.push((row, low));
                        tree.push((v - 1, u, 0));
                        (row, u, low) = (child, id, id);
                    }
                    Err(order) => low = low.min(order),
                }
            } else {
                let (_, parent, back) = &mut tree[u as usize];
                *back = low;
                let Some((rest, prev)) = stack.pop() else {
                    break;
                };
                if low >= *parent {
                    return None;
                }
                (row, u, low) = (rest, *parent, prev.min(low));
            }
        }
        if low != 1 || tree.len() != n + 1 {
            return None;
        }
        let mut links = vec![[0u32; 2]; n + 1];
        let mut right = vec![false; n + 1];
        links[1][1] = 2;
        links[2][0] = 1;
        for (i, &(_, parent, back)) in tree.iter().enumerate().skip(3) {
            // Insert on the side of the parent containing the low point.
            let side = usize::from(right[back as usize]);
            let other = std::mem::replace(&mut links[parent as usize][side], i as u32);
            links[other as usize][1 - side] = i as u32;
            links[i][side] = other;
            links[i][1 - side] = parent;
            right[parent as usize] = side == 0;
        }
        let mut ranks = vec![0; n];
        let mut v = 1;
        for rank in 0..n as u32 {
            ranks[tree[v].0 as usize] = rank;
            v = links[v][1] as usize;
        }
        Some(ranks)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        algorithm::SliceCombinationsExt,
        tools::{Xorshift, testutil::simple_graphs},
    };

    fn check(graph: &UndirectedEdgeListGraph, s: usize, t: usize) {
        let n = graph.vertices_size();
        let valid = |ranks: &[u32]| {
            graph.vertices().all(|v| {
                let mut lower = v == s;
                let mut higher = v == t;
                for &(a, b) in graph.edges() {
                    let other = if a == v {
                        b
                    } else if b == v {
                        a
                    } else {
                        continue;
                    };
                    lower |= ranks[other] < ranks[v];
                    higher |= ranks[other] > ranks[v];
                }
                lower && higher
            })
        };
        if let Some(mut ranks) = graph.st_numbering(s, t) {
            assert_eq!(ranks[s], 0);
            assert_eq!(ranks[t], n as u32 - 1);
            assert!(valid(&ranks));
            ranks.sort_unstable();
            assert!(ranks.into_iter().eq(0..n as u32));
        } else {
            let mut middle: Vec<_> = (1..n as u32 - 1).collect();
            let mut ranks = vec![0; n];
            ranks[t] = n as u32 - 1;
            loop {
                for (v, &r) in graph.vertices().filter(|&v| v != s && v != t).zip(&middle) {
                    ranks[v] = r;
                }
                assert!(!valid(&ranks));
                if !middle.next_permutation() {
                    break;
                }
            }
        }
    }

    #[test]
    fn st_numbering() {
        check(&UndirectedEdgeListGraph::new(1), 0, 0);
        for n in 2..=5 {
            for edges in simple_graphs(n) {
                let graph = UndirectedEdgeListGraph::from_edges(n, edges);
                for s in 0..n {
                    for t in 0..n {
                        if s == t {
                            assert!(graph.st_numbering(s, t).is_none());
                        } else {
                            check(&graph, s, t);
                        }
                    }
                }
            }
        }
        let mut rng = Xorshift::default();
        for n in 6..=8 {
            for _ in 0..6_000 {
                let s = rng.random(0..n);
                let t = (s + rng.random(1..n)) % n;
                let edges = std::iter::once((s, s))
                    .chain([(s, t), (s, t)])
                    .chain((0..rng.random(0..=3 * n)).map(|_| rng.random((0..n, 0..n))));
                check(&UndirectedEdgeListGraph::from_edges(n, edges), s, t);
            }
        }
    }
}
