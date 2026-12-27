use super::UndirectedEdgeListGraph;

impl UndirectedEdgeListGraph {
    /// Visits every nonempty clique of a simple undirected graph on at most 128 vertices.
    /// `extend` takes the state of a clique, initially `empty`, and a vertex larger than all of its
    /// vertices, and returns the state of the clique with that vertex.
    pub fn for_each_clique<T>(&self, empty: T, mut extend: impl FnMut(&T, usize) -> T) {
        let n = self.vertices_size();
        assert!(n <= 128);
        let mut adj = [0u128; 128];
        for &(u, v) in self.edges() {
            adj[u.min(v)] |= 1 << u.max(v);
        }
        let vertices = if n == 0 { 0 } else { u128::MAX >> (128 - n) };
        visit(&adj, vertices, &empty, &mut extend);
    }
}

fn visit<T>(
    adj: &[u128; 128],
    mut vertices: u128,
    state: &T,
    extend: &mut impl FnMut(&T, usize) -> T,
) {
    while vertices != 0 {
        let v = vertices.trailing_zeros() as usize;
        vertices &= vertices - 1;
        let next = extend(state, v);
        let common = vertices & adj[v];
        if common != 0 {
            visit(adj, common, &next, extend);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::{Xorshift, testutil::simple_graphs};

    #[test]
    fn cliques() {
        let mut rng = Xorshift::default();
        for k in 0..=6 {
            for edges in simple_graphs(k) {
                let n = if edges.is_empty() {
                    k
                } else if rng.gen_bool(0.5) {
                    128
                } else {
                    rng.random(k..=128)
                };
                let mut label: Vec<_> = (0..n).collect();
                rng.shuffle(&mut label);
                let edges: Vec<_> = edges
                    .into_iter()
                    .map(|(u, v)| (label[u], label[v]))
                    .collect();
                let mut expected: Vec<_> = label[k..].iter().map(|&v| 1u128 << v).collect();
                for mask in 1usize..1 << k {
                    let set = (0..k)
                        .filter(|i| mask >> i & 1 != 0)
                        .fold(0, |set, i| set | 1 << label[i]);
                    let size = mask.count_ones() as usize;
                    let count = edges
                        .iter()
                        .filter(|&&(u, v)| set >> u & set >> v & 1 != 0)
                        .count();
                    if count == size * (size - 1) / 2 {
                        expected.push(set);
                    }
                }
                let mut found = vec![];
                UndirectedEdgeListGraph::from_edges(n, edges).for_each_clique(0, |&set, v| {
                    assert!(set < 1 << v);
                    found.push(set | 1 << v);
                    set | 1 << v
                });
                found.sort_unstable();
                expected.sort_unstable();
                assert_eq!(found, expected);
            }
        }
    }
}
