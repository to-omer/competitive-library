use super::EdgeListGraph;

impl<D> EdgeListGraph<D> {
    /// Prüfer code of the underlying tree, removing the least numbered leaf first.
    /// Trees with fewer than three vertices have the empty code.
    pub fn prufer_code(&self) -> Vec<usize> {
        let n = self.vertices_size();
        let mut nodes = vec![(0u32, 0u32); n];
        for &(u, v) in self.edges() {
            nodes[u].0 += 1;
            nodes[u].1 ^= v as u32;
            nodes[v].0 += 1;
            nodes[v].1 ^= u as u32;
        }
        let mut scan = 0;
        let mut leaf = n;
        (2..n)
            .map(move |_| {
                if leaf >= scan {
                    while nodes[scan].0 != 1 {
                        scan += 1;
                    }
                    leaf = scan;
                    scan += 1;
                }
                let p = nodes[leaf].1 as usize;
                let node = &mut nodes[p];
                node.0 -= 1;
                node.1 ^= leaf as u32;
                leaf = if node.0 == 1 { p } else { n };
                p
            })
            .collect()
    }
}

/// Decodes a Prüfer code of length `n.saturating_sub(2)` in linear time.
/// Yields (leaf, parent) pairs in removal order, rooted at n - 1.
pub fn prufer_edges(
    n: usize,
    code: &[usize],
) -> impl ExactSizeIterator<Item = (usize, usize)> + '_ {
    assert_eq!(code.len(), n.saturating_sub(2));
    let mut count = vec![0u32; n];
    for &v in code {
        count[v] += 1;
    }
    let mut scan = 0;
    let mut prev = n;
    (1..n).map(move |i| {
        // Only the last parent can become a leaf behind the scan.
        let leaf = if prev < scan {
            prev
        } else {
            while count[scan] != 0 {
                scan += 1;
            }
            scan += 1;
            scan - 1
        };
        let Some(&p) = code.get(i - 1) else {
            return (leaf, n - 1);
        };
        count[p] -= 1;
        prev = if count[p] == 0 { p } else { n };
        (leaf, p)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{graph::DirectedEdgeListGraph, tools::testutil::exhaustive_sequences};

    #[test]
    fn prufer_code() {
        for n in 0usize..=7 {
            let len = n.saturating_sub(2);
            for code in exhaustive_sequences(0..n, len..=len) {
                let mut degree = vec![1; n];
                for &v in &code {
                    degree[v] += 1;
                }
                let mut edges = Vec::new();
                for &p in code.iter().chain((n >= 2).then_some(&n.saturating_sub(1))) {
                    let v = degree.iter().position(|&d| d == 1).unwrap();
                    edges.push((v, p));
                    degree[v] -= 1;
                    degree[p] -= 1;
                }
                assert!(prufer_edges(n, &code).eq(edges.iter().copied()));
                for edge in edges.iter_mut().step_by(2) {
                    *edge = (edge.1, edge.0);
                }
                let actual =
                    DirectedEdgeListGraph::from_edges(n, edges.into_iter().rev()).prufer_code();
                assert_eq!(actual, code);
            }
        }
    }
}
