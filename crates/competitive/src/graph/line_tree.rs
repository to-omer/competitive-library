use super::{KruskalTree, RangeMinimumQuery};
use std::cmp::Reverse;

/// Constant-time path maxima in a minimum spanning forest.
#[derive(Clone, Debug)]
pub struct LineTree<T> {
    index: Vec<u32>,
    weights: Vec<T>,
    rmq: RangeMinimumQuery<Reverse<u32>>,
}

impl<T> KruskalTree<T>
where
    T: Copy,
{
    pub fn line_tree(&self) -> LineTree<T> {
        let n = self.vertices_size() - self.merges().len();
        let mut size = vec![1u32; self.vertices_size()];
        let values = if n <= u32::BITS as usize {
            // A split sets its bit only on the right. The highest differing bit
            // identifies the last merge between two leaves, or a forest boundary.
            for (i, &v) in self.roots().iter().enumerate() {
                size[v] = 1 << (self.merges().len() + i);
            }
            for (v, [x, y], _) in self.merges().rev() {
                size[x] = size[v];
                size[y] = size[v] | (1 << (v - n));
            }
            Vec::new()
        } else {
            for (v, [x, y], _) in self.merges() {
                size[v] = size[x] + size[y];
            }
            // Each merge puts its weight between the two contiguous leaf intervals.
            // Replace sizes with left endpoints as the intervals are split.
            let mut start = 0;
            for &v in self.roots() {
                let len = size[v];
                size[v] = start;
                start += len;
            }
            let mut values = vec![Reverse(u32::MAX); n.saturating_sub(1)];
            for (v, [x, y], _) in self.merges().rev() {
                size[y] = size[v] + size[x];
                size[x] = size[v];
                values[size[y] as usize - 1] = Reverse((v - n) as u32);
            }
            values
        };
        size.truncate(n);
        LineTree {
            index: size,
            weights: self.merges().map(|(_, _, &w)| w).collect(),
            rmq: RangeMinimumQuery::new(values),
        }
    }
}

impl<T> LineTree<T>
where
    T: Copy,
{
    /// Minimum possible maximum edge weight. Returns `None` for equal or disconnected vertices.
    pub fn path_max(&self, u: usize, v: usize) -> Option<T> {
        let (i, j) = (self.index[u] as usize, self.index[v] as usize);
        if i == j {
            return None;
        }
        let last = if self.index.len() <= u32::BITS as usize {
            (i ^ j).ilog2()
        } else {
            self.rmq.fold(i.min(j), i.max(j)).0
        };
        self.weights.get(last as usize).copied()
    }
}

#[cfg(test)]
mod tests {
    use crate::{graph::UndirectedEdgeListGraph, tools::Xorshift};

    #[test]
    fn line_tree() {
        let mut rng = Xorshift::default();
        for n in 0usize..=40 {
            let cases = (0..=n).map(|m| (m, false));
            let extra = [(n.saturating_sub(1), true), (4 * n, false)];
            for (m, path) in cases.chain(extra.into_iter().filter(|_| n > 0)) {
                let mut graph = Vec::new();
                let mut weights = Vec::new();
                let mut dist = vec![vec![i64::MAX; n]; n];
                for i in 0..m {
                    let (u, v) = if path {
                        (i, i + 1)
                    } else if m >= n {
                        (rng.random(0..n), rng.random(0..n))
                    } else if i < n / 2 {
                        (2 * i, 2 * i + 1)
                    } else {
                        (i, i)
                    };
                    let w = rng.random(-10i32..=10);
                    graph.push((u, v));
                    weights.push(w);
                    dist[u][v] = dist[u][v].min(w as i64);
                    dist[v][u] = dist[u][v];
                }
                for k in 0..n {
                    for u in 0..n {
                        for v in 0..n {
                            dist[u][v] = dist[u][v].min(dist[u][k].max(dist[k][v]));
                        }
                    }
                }
                let g = UndirectedEdgeListGraph::from_edges(n, graph);
                let line = g.kruskal_tree(|i| weights[i]).line_tree();
                for (u, row) in dist.iter().enumerate() {
                    for (v, &d) in row.iter().enumerate() {
                        let expected = (u != v && d != i64::MAX).then_some(d as i32);
                        assert_eq!(line.path_max(u, v), expected);
                    }
                }
            }
        }
    }
}
