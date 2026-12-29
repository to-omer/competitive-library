use super::{
    EdgeListGraph, RadixSortKey, SliceSortExt, prefetch_block, union_find::MergingUnionFind,
};

/// A binary merge forest. Original vertices are leaves; merge i creates vertex n + i.
/// Use `line_tree` for path maxima without the merge history.
#[derive(Clone, Debug)]
pub struct KruskalTree<T> {
    leaves: usize,
    children: Vec<[u32; 2]>,
    weights: Vec<T>,
    roots: Vec<usize>,
}

impl<D> EdgeListGraph<D> {
    /// Merges components by (weight, edge ID), ignoring edge directions.
    /// Use `minimum_spanning_tree` for the selected edges alone.
    pub fn kruskal_tree<T>(&self, weight: impl Fn(usize) -> T) -> KruskalTree<T>
    where
        T: RadixSortKey,
    {
        let n = self.vertices_size();
        let mut edges: Vec<_> = (0..self.edges_size() as u32)
            .map(|i| (weight(i as usize), i))
            .collect();
        if !edges.is_sorted_by_key(|e| e.0) {
            // Reversing equal weights would break the tie by edge ID.
            if edges.windows(2).all(|e| e[0].0 > e[1].0) {
                edges.reverse();
            } else {
                edges.radix_sort_by_key(|e| e.0);
            }
        }
        let capacity = n.saturating_sub(1).min(edges.len());
        let mut children = Vec::with_capacity(capacity);
        let mut weights = Vec::with_capacity(capacity);
        let mut uf = MergingUnionFind::new_with_merger(
            n,
            |v| v as u32,
            |a, b| {
                let parent = n + children.len();
                children.push([*a, *b]);
                *a = parent as u32;
            },
        );
        let mut edges = edges.into_iter();
        while let Some((w, i)) = edges.next() {
            if let Some(&(_, next)) = edges.as_slice().get(31) {
                prefetch_block(&self[next as usize]);
            }
            let (u, v) = self[i as usize];
            if uf.unite(u, v) {
                weights.push(w);
                if weights.len() + 1 == n {
                    break;
                }
            }
        }
        let roots = if weights.len() + 1 == n {
            vec![n + weights.len() - 1]
        } else {
            let mut roots: Vec<_> = uf.roots().collect();
            for v in &mut roots {
                *v = *uf.merge_data(*v) as usize;
            }
            roots
        };
        KruskalTree {
            leaves: n,
            children,
            weights,
            roots,
        }
    }
}

impl<T> KruskalTree<T> {
    pub fn vertices_size(&self) -> usize {
        self.leaves + self.children.len()
    }

    pub fn roots(&self) -> &[usize] {
        &self.roots
    }

    /// Yields (parent, children, weight) in merge order.
    pub fn merges(
        &self,
    ) -> impl DoubleEndedIterator<Item = (usize, [usize; 2], &T)> + ExactSizeIterator {
        self.children
            .iter()
            .zip(&self.weights)
            .enumerate()
            .map(|(i, (c, w))| (self.leaves + i, c.map(|v| v as usize), w))
    }
}

#[cfg(test)]
mod tests {
    use crate::{graph::UndirectedEdgeListGraph, tools::Xorshift};

    #[test]
    fn kruskal_tree() {
        let mut rng = Xorshift::default();
        for n in 0..=96 {
            for m in (0..=n).chain([4 * n, 1025].into_iter().filter(|_| n > 0)) {
                let mut edges = Vec::new();
                let mut weights = Vec::new();
                for i in 0..m {
                    edges.push(if m >= n {
                        (rng.random(0..n), rng.random(0..n))
                    } else if i < n / 2 {
                        (2 * i, 2 * i + 1)
                    } else {
                        (i, i)
                    });
                    weights.push(if m >= n {
                        rng.random(-8i32..=8)
                    } else {
                        match m % 3 {
                            0 => -(i as i32 / 2),
                            1 => i as i32,
                            _ => -(i as i32),
                        }
                    });
                }
                let graph = UndirectedEdgeListGraph::from_edges(n, edges);
                let tree = graph.kruskal_tree(|i| weights[i]);
                let mut order: Vec<_> = (0..weights.len()).collect();
                order.sort_by_key(|&i| weights[i]);
                let mut roots: Vec<_> = (0..n).collect();
                let mut next = n;
                let mut merges = tree.merges();
                for i in order {
                    let (u, v) = graph[i];
                    let (a, b) = (roots[u], roots[v]);
                    if a == b {
                        continue;
                    }
                    let (p, [x, y], &w) = merges.next().unwrap();
                    assert_eq!((p, w), (next, weights[i]));
                    assert_eq!([x.min(y), x.max(y)], [a.min(b), a.max(b)]);
                    for root in &mut roots {
                        if *root == a || *root == b {
                            *root = p;
                        }
                    }
                    next += 1;
                }
                assert_eq!(tree.vertices_size(), next);
                roots.sort_unstable();
                roots.dedup();
                let mut actual = tree.roots().to_vec();
                actual.sort_unstable();
                assert_eq!(actual, roots);
            }
        }
    }
}
