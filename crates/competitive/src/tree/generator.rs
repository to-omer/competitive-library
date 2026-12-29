use super::{RandomSpec, UndirectedSparseGraph, Xorshift, prufer_edges};

/// Generate Tree with Prüfer sequence
pub struct PruferSequence<T>(pub T);

impl<T: RandomSpec<usize>> RandomSpec<UndirectedSparseGraph> for PruferSequence<T> {
    fn rand(&self, rng: &mut Xorshift) -> UndirectedSparseGraph {
        let n = rng.random(&self.0);
        let edges = prufer_edges(
            n,
            &rng.random_iter(0..n)
                .take(n.saturating_sub(2))
                .collect::<Vec<usize>>(),
        )
        .collect();
        UndirectedSparseGraph::from_edges(n, edges)
    }
}

pub struct PathTree<T>(pub T);

impl<T: RandomSpec<usize>> RandomSpec<UndirectedSparseGraph> for PathTree<T> {
    fn rand(&self, rng: &mut Xorshift) -> UndirectedSparseGraph {
        let n = rng.random(&self.0);
        let edges = (1..n).map(|u| (u - 1, u)).collect();
        UndirectedSparseGraph::from_edges(n, edges)
    }
}

pub struct StarTree<T>(pub T);

impl<T: RandomSpec<usize>> RandomSpec<UndirectedSparseGraph> for StarTree<T> {
    fn rand(&self, rng: &mut Xorshift) -> UndirectedSparseGraph {
        let n = rng.random(&self.0);
        let edges = (1..n).map(|u| (0, u)).collect();
        UndirectedSparseGraph::from_edges(n, edges)
    }
}

pub struct MixedTree<T>(pub T);

impl<T: RandomSpec<usize>> RandomSpec<UndirectedSparseGraph> for MixedTree<T> {
    fn rand(&self, rng: &mut Xorshift) -> UndirectedSparseGraph {
        fn rand_inner(n: usize, rng: &mut Xorshift) -> Vec<(usize, usize)> {
            let mut edges = Vec::with_capacity(n.saturating_sub(1));
            if n >= 2 {
                let k = rng.random(1..n);
                for n in [k, n - k].iter().cloned() {
                    let ty = rng.rand(6);
                    match ty {
                        0 => {
                            let code: Vec<_> =
                                rng.random_iter(0..n).take(n.saturating_sub(2)).collect();
                            edges.extend(prufer_edges(n, &code));
                        }
                        1 => edges.extend((1..n).map(|u| (u - 1, u))),
                        2 => edges.extend((1..n).map(|u| (0, u))),
                        _ => edges.extend(rand_inner(n, rng)),
                    }
                }
                for (u, v) in edges[k - 1..].iter_mut() {
                    *u += k;
                    *v += k;
                }
                edges.push((rng.random(0..k), rng.random(k..n)));
            }
            edges
        }
        let n = rng.random(&self.0);
        let edges = rand_inner(n, rng);
        UndirectedSparseGraph::from_edges(n, edges)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::Graph;
    use crate::tools::testutil::sample_usize;

    fn is_connected(g: &UndirectedSparseGraph) -> bool {
        let n = g.vertices_size();
        if n == 0 {
            return true;
        }
        let mut vis = vec![false; n];
        let mut stack = vec![0];
        let mut acc = 0usize;
        vis[0] = true;
        while let Some(u) = stack.pop() {
            acc += 1;
            for a in g.neighbors(u) {
                if !vis[a.to] {
                    vis[a.to] = true;
                    stack.push(a.to);
                }
            }
        }
        acc == n
    }

    fn is_tree(g: &UndirectedSparseGraph) -> bool {
        let n = g.vertices_size();
        let m = g.edges_size();
        (n == 0 || m + 1 == n) && is_connected(g)
    }

    #[test]
    fn test_tree_generators() {
        let mut rng = Xorshift::default();
        for n in (0..=20).chain(sample_usize(&mut rng, 16, 0..=10_000, 100)) {
            for graph in [
                rng.random(PruferSequence(n)),
                rng.random(MixedTree(n)),
                rng.random(PathTree(n)),
                rng.random(StarTree(n)),
            ] {
                assert_eq!(graph.vertices_size(), n);
                assert!(is_tree(&graph));
            }
            let path = rng.random(PathTree(n));
            assert!(path.vertices().all(|v| path.neighbors(v).len() <= 2));
            let star = rng.random(StarTree(n));
            if n > 0 {
                assert_eq!(star.neighbors(0).len(), n - 1);
            }
        }
    }
}
