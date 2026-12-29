use super::RootedTree;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TreeCenter {
    One(usize),
    Two(usize, usize),
}

impl<E> RootedTree<E> {
    /// Returns the middle vertex or the two middle vertices of an unweighted
    /// diameter. Two centers are returned in increasing vertex order.
    pub fn center(&self) -> TreeCenter {
        let mut longest = vec![(0u32, 0u32); self.vertices_size()];
        let (mut length, mut u) = (0, self.root());
        for (v, p) in self.bottom_up() {
            let height = longest[v].0 + 1;
            let candidate = longest[p].0 + height;
            if candidate > length {
                length = candidate;
                u = p;
            }
            if height > longest[p].0 {
                longest[p] = (height, v as u32);
            }
        }
        // The middle lies on the longer arm, counting from the fork of the diameter.
        for _ in length.div_ceil(2)..longest[u].0 {
            u = longest[u].1 as usize;
        }
        if length % 2 == 0 {
            return TreeCenter::One(u);
        }
        let v = longest[u].1 as usize;
        if u < v {
            TreeCenter::Two(u, v)
        } else {
            TreeCenter::Two(v, u)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        graph::{ShortestPathExt, UndirectedSparseGraph},
        tools::{
            Xorshift,
            testutil::{exhaustive_sequences, sample_usize},
        },
        tree::{MixedTree, PathTree, PruferSequence, StarTree},
    };

    impl UndirectedSparseGraph {
        fn naive_tree_center(&self) -> TreeCenter {
            let mut md: Vec<_> = self
                .vertices()
                .map(|u| {
                    (
                        self.standard_sp_additive()
                            .bfs_distance([u], |_| 1usize)
                            .into_iter()
                            .max()
                            .unwrap_or_default(),
                        u,
                    )
                })
                .collect();
            md.sort_unstable();
            if md.len() == 1 {
                TreeCenter::One(md[0].1)
            } else if md.len() >= 2 {
                if md[0].0 == md[1].0 {
                    TreeCenter::Two(md[0].1, md[1].1)
                } else {
                    TreeCenter::One(md[0].1)
                }
            } else {
                panic!("vertex size should be larger than one.");
            }
        }
    }

    #[test]
    fn test_center() {
        // Prüfer sequences enumerate every labelled tree through six vertices.
        let exhaustive = (1usize..=6).flat_map(|n| {
            let len = n.saturating_sub(2);
            exhaustive_sequences(0..n, len..=len).map(move |sequence| {
                let mut degrees = vec![1; n];
                for &v in &sequence {
                    degrees[v] += 1;
                }
                let mut edges = Vec::new();
                for v in sequence {
                    let leaf = degrees.iter().position(|&d| d == 1).unwrap();
                    edges.push((leaf, v));
                    degrees[leaf] -= 1;
                    degrees[v] -= 1;
                }
                let leaves: Vec<_> = (0..n).filter(|&v| degrees[v] == 1).collect();
                if let &[a, b] = leaves.as_slice() {
                    edges.push((a, b));
                }
                UndirectedSparseGraph::from_edges(n, edges)
            })
        });
        let mut rng = Xorshift::default();
        let mut sizes = sample_usize(&mut rng, 16, 7..=200, 200);
        sizes.sort_unstable();
        sizes.dedup();
        let random = sizes.into_iter().flat_map(|n| {
            [
                rng.random(PathTree(n)),
                rng.random(StarTree(n)),
                rng.random(PruferSequence(n)),
                rng.random(MixedTree(n)),
            ]
        });
        for graph in exhaustive.chain(random) {
            let expected = graph.naive_tree_center();
            assert_eq!(graph.rooted_tree(0).center(), expected);
            let center = RootedTree::from_edges_at_center(
                graph.vertices_size(),
                graph.edges.iter().copied(),
            )
            .root();
            match expected {
                TreeCenter::One(x) => assert_eq!(center, x),
                TreeCenter::Two(x, y) => assert!(center == x || center == y),
            }
        }
    }
}
