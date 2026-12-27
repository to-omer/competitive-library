use super::{UndirectedEdgeListGraph, Zero};
use std::ops::{AddAssign, Mul};

impl UndirectedEdgeListGraph {
    /// Visits each triangle of a simple undirected graph once in O(n + m sqrt(m)) time.
    /// The order of its vertices is unspecified.
    pub fn for_each_triangle(&self, mut visit: impl FnMut(usize, usize, usize)) {
        let n = self.vertices_size();
        let graph = ForwardGraph::new(self);
        let mut marked = vec![false; n];
        for u in 0..n {
            let row = graph.row(u);
            for &v in row {
                marked[v as usize] = true;
            }
            for &v in row {
                for &w in graph.row(v as usize) {
                    if marked[w as usize] {
                        visit(u, v as usize, w as usize);
                    }
                }
            }
            for &v in row {
                marked[v as usize] = false;
            }
        }
    }

    /// Returns the sum over triangles of a simple undirected graph of the product of vertex weights.
    /// Faster than summing with [`Self::for_each_triangle`], since it multiplies only once per edge.
    /// `A` accumulates weights without reduction and must hold the sum of all of them.
    pub fn sum_triangle_products<T, A>(&self, weights: &[T]) -> T
    where
        T: Copy + Zero + From<A> + AddAssign + Mul<Output = T>,
        A: Copy + Zero + From<T> + AddAssign,
    {
        assert_eq!(weights.len(), self.vertices_size());
        let graph = ForwardGraph::new(self);
        let mut marked = vec![A::zero(); weights.len()];
        let mut total = T::zero();
        for (u, &weight) in weights.iter().enumerate() {
            let row = graph.row(u);
            for &v in row {
                marked[v as usize] = A::from(weights[v as usize]);
            }
            let mut sum = T::zero();
            for &v in row {
                // Unrolled, since the speed of a single-element loop varies with its code placement.
                let (chunks, rest) = graph.row(v as usize).as_chunks::<4>();
                let mut common = A::zero();
                for chunk in chunks {
                    for &w in chunk {
                        common += marked[w as usize];
                    }
                }
                for &w in rest {
                    common += marked[w as usize];
                }
                sum += weights[v as usize] * T::from(common);
            }
            total += weight * sum;
            for &v in row {
                marked[v as usize] = A::zero();
            }
        }
        total
    }
}

struct ForwardGraph {
    start: Vec<u32>,
    to: Vec<u32>,
}

impl ForwardGraph {
    fn new(graph: &UndirectedEdgeListGraph) -> Self {
        let n = graph.vertices_size();
        let mut degree = vec![0u32; n];
        let mut edges: Vec<_> = graph
            .edges()
            .map(|&(u, v)| {
                degree[u] += 1;
                degree[v] += 1;
                (u as u32, v as u32)
            })
            .collect();
        let mut start = vec![0u32; n + 1];
        for (u, v) in &mut edges {
            if (degree[*u as usize], *u) > (degree[*v as usize], *v) {
                std::mem::swap(u, v);
            }
            start[*u as usize] += 1;
        }
        for i in 0..n {
            start[i + 1] += start[i];
        }
        let mut to = vec![0; edges.len()];
        for (u, v) in edges {
            start[u as usize] -= 1;
            to[start[u as usize] as usize] = v;
        }
        Self { start, to }
    }

    fn row(&self, u: usize) -> &[u32] {
        &self.to[self.start[u] as usize..self.start[u + 1] as usize]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::{Xorshift, testutil::simple_graphs};

    #[test]
    fn triangles() {
        let mut rng = Xorshift::default();
        let weights = [-7i64, 1, 2, 3, -5, 11];
        for n in 0..=6 {
            for mut edges in simple_graphs(n) {
                let mut expected = vec![];
                let mut sum = 0;
                for c in 0..n {
                    for b in 0..c {
                        for a in 0..b {
                            if [(a, b), (a, c), (b, c)].iter().all(|e| edges.contains(e)) {
                                expected.push([a, b, c]);
                                sum += weights[a] * weights[b] * weights[c];
                            }
                        }
                    }
                }
                expected.sort_unstable();
                for (u, v) in &mut edges {
                    if rng.gen_bool(0.5) {
                        std::mem::swap(u, v);
                    }
                }
                rng.shuffle(&mut edges);
                let mut found = vec![];
                let graph = UndirectedEdgeListGraph::from_edges(n, edges);
                graph.for_each_triangle(|a, b, c| {
                    let mut triangle = [a, b, c];
                    triangle.sort_unstable();
                    found.push(triangle);
                });
                found.sort_unstable();
                assert_eq!(found, expected);
                assert_eq!(graph.sum_triangle_products::<_, i64>(&weights[..n]), sum);
            }
        }
    }
}
