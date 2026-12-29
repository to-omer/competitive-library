use super::{RootedTree, TreeEdge, Zero};

impl<E> RootedTree<E>
where
    E: TreeEdge,
{
    /// `(diameter, vertex_path)` for the whole tree.
    /// `weight` maps edge labels to nonnegative values.
    pub fn diameter<T>(&self, weight: impl Fn(E::Id) -> T) -> (T, Vec<usize>)
    where
        T: Clone + Ord + Zero + std::ops::Add<Output = T>,
    {
        let n = self.vertices_size();
        let mut farthest: Vec<_> = (0..n).map(|u| (T::zero(), u as u32, 0u32)).collect();
        let root = self.root() as u32;
        let (mut diameter, mut left, mut right, mut center) = (T::zero(), root, root, root);
        for (u, p, e) in self.bottom_up_edges() {
            farthest[u].2 = p as u32;
            let distance = farthest[u].0.clone() + weight(e);
            let candidate = distance.clone() + farthest[p].0.clone();
            if diameter < candidate {
                diameter = candidate;
                left = farthest[u].1;
                right = farthest[p].1;
                center = p as u32;
            }
            if farthest[p].0 < distance {
                farthest[p].0 = distance;
                farthest[p].1 = farthest[u].1;
            }
        }
        let mut path = Vec::new();
        while left != center {
            path.push(left as usize);
            left = farthest[left as usize].2;
        }
        path.push(center as usize);
        let middle = path.len();
        while right != center {
            path.push(right as usize);
            right = farthest[right as usize].2;
        }
        path[middle..].reverse();
        (diameter, path)
    }
}

#[cfg(test)]
mod tests {
    use crate::graph::UndirectedEdgeListGraph;
    use crate::tools::testutil::exhaustive_sequences;

    #[test]
    fn test_tree_diameter() {
        for n in 1..=5usize {
            for prufer in exhaustive_sequences(0..n, n.saturating_sub(2)..=n.saturating_sub(2)) {
                let mut degree = vec![1; n];
                for &u in &prufer {
                    degree[u] += 1;
                }
                let mut edges = Vec::new();
                for u in prufer {
                    let leaf = (0..n).find(|&v| degree[v] == 1).unwrap();
                    edges.push((leaf, u));
                    degree[leaf] -= 1;
                    degree[u] -= 1;
                }
                if n > 1 {
                    let last: Vec<_> = (0..n).filter(|&u| degree[u] == 1).collect();
                    edges.push((last[0], last[1]));
                }
                let graph = UndirectedEdgeListGraph::from_edges(n, edges);
                let edges = graph.edges().as_slice();
                for weights in exhaustive_sequences(0..3u64, edges.len()..=edges.len())
                    .chain([vec![u64::MAX / edges.len().max(1) as u64; edges.len()]])
                {
                    let mut distance = vec![vec![u64::MAX; n]; n];
                    for (u, row) in distance.iter_mut().enumerate() {
                        row[u] = 0;
                    }
                    for (e, &(u, v)) in edges.iter().enumerate() {
                        distance[u][v] = weights[e];
                        distance[v][u] = weights[e];
                    }
                    for k in 0..n {
                        for u in 0..n {
                            for v in 0..n {
                                distance[u][v] = distance[u][v]
                                    .min(distance[u][k].saturating_add(distance[k][v]));
                            }
                        }
                    }
                    let (diameter, path) = graph.rooted_tree(0).diameter(|e| weights[e]);
                    assert_eq!(diameter, *distance.iter().flatten().max().unwrap());
                    assert!(!path.is_empty());
                    assert_eq!(
                        path.iter()
                            .copied()
                            .collect::<std::collections::HashSet<_>>()
                            .len(),
                        path.len()
                    );
                    let actual: u64 = path
                        .windows(2)
                        .map(|w| {
                            let e = edges
                                .iter()
                                .position(|&(u, v)| {
                                    (u == w[0] && v == w[1]) || (v == w[0] && u == w[1])
                                })
                                .unwrap();
                            weights[e]
                        })
                        .sum();
                    assert_eq!(actual, diameter);
                }
            }
        }
    }
}
