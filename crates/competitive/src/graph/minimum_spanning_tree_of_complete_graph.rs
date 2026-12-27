/// Returns the edges (vertex, parent, weight) of a minimum spanning tree of the complete graph
/// on `0..n`, rooted at 0, with each parent listed before its children.
/// `weight(u, v)` is the weight of the edge between `u` and `v` and must be symmetric.
/// Takes O(n^2) time and O(n) memory. For a graph given as a list of edges, use
/// `UndirectedEdgeListGraph::minimum_spanning_tree`.
pub fn minimum_spanning_tree_of_complete_graph<T>(
    n: usize,
    weight: impl Fn(usize, usize) -> T,
) -> Vec<(usize, usize, T)>
where
    T: Copy + PartialOrd,
{
    let mut edges: Vec<_> = (1..n).map(|v| (v, 0, weight(0, v))).collect();
    let mut rest = &mut edges[..];
    let mut u = 0;
    while let Some(&(_, _, mut min)) = rest.first() {
        let mut nearest = 0;
        for (i, edge) in rest.iter_mut().enumerate() {
            let w = weight(u, edge.0);
            if w < edge.2 {
                *edge = (edge.0, u, w);
            }
            if edge.2 < min {
                (nearest, min) = (i, edge.2);
            }
        }
        rest.swap(0, nearest);
        u = rest[0].0;
        rest = &mut rest[1..];
    }
    edges
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::Xorshift;

    #[test]
    fn no_edge_lighter_than_its_tree_path() {
        let mut rng = Xorshift::default();
        for n in (0..=40).cycle().take(2000) {
            for (low, high) in [
                (i32::MIN, i32::MIN + 1),
                (i32::MAX - 1, i32::MAX),
                (-3, 3),
                (i32::MIN, i32::MAX),
            ] {
                let a: Vec<_> = rng.random_iter(low..=high).take(n * n).collect();
                let weight = |u: usize, v: usize| a[u.max(v) * n + u.min(v)];
                let tree = minimum_spanning_tree_of_complete_graph(n, weight);
                assert_eq!(tree.len(), n.saturating_sub(1));
                let mut path_max = vec![vec![i32::MIN; n]; n];
                let mut reached = vec![0];
                for (v, p, w) in tree {
                    assert!(reached.contains(&p) && !reached.contains(&v));
                    assert_eq!(w, weight(v, p));
                    for &x in &reached {
                        path_max[v][x] = w.max(path_max[p][x]);
                        path_max[x][v] = path_max[v][x];
                        assert!(path_max[v][x] <= weight(v, x));
                    }
                    reached.push(v);
                }
            }
        }
    }
}
