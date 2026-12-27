use super::{UndirectedEdgeListGraph, Zero};
use std::ops::{Add, Sub};

impl UndirectedEdgeListGraph {
    /// Returns a largest independent set of an undirected graph on at most 64 vertices.
    /// Loops forbid their endpoints. Parallel edges are allowed.
    /// For larger bipartite graphs, use `BipartiteMatching`.
    pub fn maximum_independent_set(&self) -> Vec<usize> {
        let n = self.vertices_size();
        self.maximum_weight_independent_set(&[1u8; 64][..n]).1
    }

    /// Returns the maximum total vertex weight and an independent set attaining it.
    /// As in `maximum_independent_set`, at most 64 vertices are supported. The empty set is allowed.
    pub fn maximum_weight_independent_set<T>(&self, weights: &[T]) -> (T, Vec<usize>)
    where
        T: Copy + Ord + Zero + Add<Output = T> + Sub<Output = T>,
    {
        assert_eq!(weights.len(), self.vertices_size());
        assert!(weights.len() <= 64);
        let mut adj = [0u64; 64];
        let mut vertices = 0;
        for (v, &w) in weights.iter().enumerate() {
            if w > T::zero() {
                vertices |= 1 << v;
            }
        }
        for &(u, v) in self.edges() {
            if u == v {
                vertices &= !(1 << u);
            } else {
                adj[u] |= 1 << v;
                adj[v] |= 1 << u;
            }
        }
        let (value, mask) = search(&adj, &mut weights.to_vec(), vertices);
        let set = (0..weights.len()).filter(|v| mask >> v & 1 != 0).collect();
        (value, set)
    }
}

fn search<T>(adj: &[u64; 64], weights: &mut [T], vertices: u64) -> (T, u64)
where
    T: Copy + Ord + Zero + Add<Output = T> + Sub<Output = T>,
{
    if vertices == 0 {
        return (T::zero(), 0);
    }
    let mut component = 0;
    let mut queue = vertices & vertices.wrapping_neg();
    let mut pivot = 0;
    let mut degree = 0;
    while queue != 0 {
        let v = queue.trailing_zeros() as usize;
        let bit = 1 << v;
        component |= bit;
        let neighbors = adj[v] & vertices;
        let d = neighbors.count_ones();
        if d <= 1 {
            let w = weights[v];
            let u = neighbors.trailing_zeros() as usize;
            if d == 0 || w >= weights[u] {
                let (value, set) = search(adj, weights, vertices & !neighbors ^ bit);
                return (value + w, set | bit);
            }
            // Charge the leaf's weight unconditionally, discounting its sole neighbor.
            let old = weights[u];
            weights[u] = old - w;
            let (value, set) = search(adj, weights, vertices ^ bit);
            weights[u] = old;
            return (
                value + w,
                if set & neighbors == 0 { set | bit } else { set },
            );
        }
        if d > degree {
            pivot = v;
            degree = d;
        }
        queue = (queue | neighbors) & !component;
    }
    if component != vertices {
        let (a, x) = search(adj, weights, component);
        let (b, y) = search(adj, weights, vertices ^ component);
        return (a + b, x | y);
    }
    let bit = 1 << pivot;
    let rest = vertices ^ bit;
    let (value, set) = search(adj, weights, rest & !adj[pivot]);
    (value + weights[pivot], set | bit).max(search(adj, weights, rest))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::{Xorshift, testutil::simple_graphs};
    use std::iter;

    #[test]
    fn independent_sets() {
        let mut rng = Xorshift::default();
        for k in 0..=6 {
            for edges in simple_graphs(k) {
                let n = if edges.is_empty() {
                    k
                } else if rng.gen_bool(0.5) {
                    64
                } else {
                    rng.random(k..=64)
                };
                let mut label: Vec<_> = (0..n).collect();
                rng.shuffle(&mut label);
                let mut edges: Vec<_> = edges
                    .into_iter()
                    .map(|(u, v)| (label[u], label[v]))
                    .collect();
                if let Some(&(u, v)) = edges.first() {
                    edges.push((v, u));
                }
                if n > 0 && rng.gen_bool(0.25) {
                    let u = rng.random(0..n);
                    edges.push((u, u));
                }
                let graph = UndirectedEdgeListGraph::from_edges(n, edges);
                let independent =
                    |set: u64| graph.edges().all(|&(u, v)| set >> u & set >> v & 1 == 0);
                let weights: Vec<i64> = (0..n).map(|_| rng.random(-2..=8)).collect();
                for weights in [vec![1; n], weights] {
                    let rest: i64 = label[k..]
                        .iter()
                        .filter(|&&v| independent(1 << v))
                        .map(|&v| weights[v].max(0))
                        .sum();
                    let best = (0..1usize << k)
                        .filter_map(|mask| {
                            let chosen = label[..k]
                                .iter()
                                .enumerate()
                                .filter(|&(i, _)| mask >> i & 1 != 0)
                                .map(|(_, &v)| v);
                            independent(chosen.clone().fold(0, |set, v| set | 1 << v))
                                .then(|| chosen.map(|v| weights[v]).sum::<i64>())
                        })
                        .max()
                        .unwrap();
                    let (value, set) = graph.maximum_weight_independent_set(&weights);
                    assert_eq!(value, best + rest);
                    let unweighted = weights
                        .iter()
                        .all(|&w| w == 1)
                        .then(|| graph.maximum_independent_set());
                    for set in iter::once(set).chain(unweighted) {
                        assert_eq!(set.iter().map(|&v| weights[v]).sum::<i64>(), value);
                        assert!(set.is_sorted_by(|u, v| u < v));
                        assert!(independent(set.iter().fold(0, |set, v| set | 1 << v)));
                    }
                }
            }
        }
    }
}
