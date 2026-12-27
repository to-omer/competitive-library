use super::{RadixSortKey, SliceSortExt, UndirectedEdgeListGraph, prefetch_block};

impl UndirectedEdgeListGraph {
    /// Returns a minimum spanning forest as a mask in input order.
    /// Equal weights are ordered by edge ID. For other orderings or non-integer
    /// weights, use `minimum_spanning_tree_from_sorted_edges`.
    pub fn minimum_spanning_tree<T>(&self, weight: impl Fn(&usize) -> T) -> Vec<bool>
    where
        T: RadixSortKey,
    {
        let mut edges: Vec<_> = (0..self.edges_size() as u32)
            .map(|id| (weight(&(id as usize)), id))
            .collect();
        edges.radix_sort_by_key(|e| e.0);
        self.kruskal(&edges, |e| e.1 as usize)
    }

    /// Runs Kruskal's algorithm on edge IDs sorted by nondecreasing weight.
    pub fn minimum_spanning_tree_from_sorted_edges(&self, edges: &[usize]) -> Vec<bool> {
        self.kruskal(edges, |&id| id)
    }

    fn kruskal<T>(&self, edges: &[T], id: impl Fn(&T) -> usize) -> Vec<bool> {
        let n = self.vertices_size();
        let mut parent: Vec<_> = (0..n as u32).collect();
        let mut selected = vec![false; self.edges_size()];
        const BATCH: usize = 32;
        if edges.len() < 2 * BATCH {
            for e in edges {
                let i = id(e);
                let (u, v) = self[i];
                selected[i] |= splice(&mut parent, u as u32, v as u32);
            }
            return selected;
        }
        let mut count = 0;
        let mut pairs = [(0, 0); BATCH];
        for (k, batch) in edges.chunks(BATCH).enumerate() {
            if let Some(next) = edges.get((k + 1) * BATCH..) {
                for edge in next.iter().take(BATCH) {
                    prefetch_block(&self[id(edge)]);
                }
            }
            let pairs = &mut pairs[..batch.len()];
            for (edge, pair) in batch.iter().zip(pairs.iter_mut()) {
                let (u, v) = self[id(edge)];
                *pair = (u as u32, v as u32);
            }
            // These ancestors stay in the same components throughout the batch.
            for (u, v) in pairs.iter_mut() {
                let (a, b) = (*u as usize, *v as usize);
                *u = parent[parent[a] as usize];
                *v = parent[parent[b] as usize];
                parent[a] = *u;
                parent[b] = *v;
            }
            for (edge, &(u, v)) in batch.iter().zip(pairs.iter()) {
                if splice(&mut parent, u, v) {
                    selected[id(edge)] = true;
                    count += 1;
                }
            }
            if count + 1 == n {
                break;
            }
        }
        selected
    }
}

// Rem's algorithm keeps `parent[x] <= x` and splices the path with the larger parent.
fn splice(parent: &mut [u32], mut u: u32, mut v: u32) -> bool {
    loop {
        let (a, b) = (parent[u as usize], parent[v as usize]);
        if a == b {
            return false;
        }
        let x = if a > b { u } else { v };
        let (p, q) = (a.max(b), a.min(b));
        parent[x as usize] = q;
        if x == p {
            return true;
        }
        (u, v) = (p, q);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::Xorshift;

    #[test]
    fn minimum_spanning_forest() {
        let mut rng = Xorshift::default();
        assert!(
            UndirectedEdgeListGraph::new(0)
                .minimum_spanning_tree(|_| 0i32)
                .is_empty()
        );
        for n in 1..=88 {
            for m in [0, 1, 31, 32, 33, 63, 64, 65, 95, 1025] {
                let mut edges = Vec::new();
                for i in 0..m {
                    let (u, v) = match i {
                        0 => (0, 0),
                        1 | 2 => (0, n - 1),
                        _ if n % 3 == 0 => (0, rng.random(0..n)),
                        _ if n % 3 == 1 => rng.random((0..n, 0..n)),
                        _ => rng.random((0..n / 2, 0..n / 2)),
                    };
                    let w = match i {
                        3 => i32::MIN,
                        4 => i32::MAX,
                        _ if n % 5 == 0 => rng.random(-2..=2),
                        _ => rng.random(..),
                    };
                    edges.push((u, v, w));
                }
                let mut seen = vec![false; n];
                let mut expected = vec![false; m];
                for _ in 0..n {
                    let best = edges
                        .iter()
                        .enumerate()
                        .filter(|&(_, &(u, v, _))| seen[u] != seen[v])
                        .min_by_key(|&(i, &(_, _, w))| (w, i));
                    if let Some((i, &(u, v, _))) = best {
                        seen[u] = true;
                        seen[v] = true;
                        expected[i] = true;
                    } else {
                        let v = seen.iter().position(|&s| !s).unwrap();
                        seen[v] = true;
                    }
                }
                let graph =
                    UndirectedEdgeListGraph::from_edges(n, edges.iter().map(|&(u, v, _)| (u, v)));
                assert_eq!(graph.minimum_spanning_tree(|&i| edges[i].2), expected);
                let mut ids: Vec<_> = (0..m).collect();
                ids.sort_by_key(|&i| edges[i].2);
                assert_eq!(
                    graph.minimum_spanning_tree_from_sorted_edges(&ids),
                    expected
                );
            }
        }
    }
}
