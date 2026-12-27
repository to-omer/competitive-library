use super::DirectedEdgeListGraph;

impl DirectedEdgeListGraph {
    /// Immediate dominators in a directed graph on `0..n`. The root is its own parent,
    /// and unreachable vertices have parent `usize::MAX`.
    pub fn dominator_tree(&self, root: usize) -> Vec<usize> {
        let n = self.vertices_size();
        // Store the DFS index beside the first two destinations. A second field above n
        // links to the previous pair instead. Vertex numbers and links are one-based.
        let mut rows = vec![(0u32, 0u32, 0u32); n];
        let mut overflow = Vec::with_capacity(self.edges_size());
        for &(u, v) in self.edges() {
            let (_, first, next) = &mut rows[u];
            if *next == 0 {
                *next = *first;
            } else {
                overflow.push((*first, *next));
                *next = (n + overflow.len()) as u32;
            }
            *first = v as u32 + 1;
        }

        let mut nodes = Vec::with_capacity(n + 1);
        let mut incoming = Vec::new();
        let mut pending = Vec::new();
        nodes.push(Node::default());
        let mut parent = 0;
        let mut target = root as u32 + 1;
        loop {
            let (index, first, next) = &mut rows[target as usize - 1];
            if *index == 0 {
                *index = nodes.len() as u32;
                nodes.push(Node {
                    vertex: target - 1,
                    parent,
                    semi: parent,
                    ..Node::default()
                });
                if *next != 0 {
                    pending.push((*index, *next));
                }
                if *first != 0 {
                    parent = *index;
                    target = *first;
                    continue;
                }
            } else {
                let node = &mut nodes[*index as usize];
                if parent <= *index {
                    node.semi = node.semi.min(parent);
                } else {
                    incoming.push((parent, node.incoming));
                    node.incoming = incoming.len() as u32;
                }
            }
            let Some((u, edge)) = pending.last_mut() else {
                break;
            };
            parent = *u;
            if *edge as usize > n {
                (target, *edge) = overflow[*edge as usize - n - 1];
            } else {
                target = *edge;
                pending.pop();
            }
        }

        // Semi-NCA. Earlier predecessors have already contributed to semi during DFS.
        // For a later predecessor, minimize over the DFS ancestors numbered above i.
        let mut links = vec![(0u32, 0u32); nodes.len()];
        for i in (2..nodes.len()).rev() {
            let mut edge = nodes[i].incoming;
            let mut semi = nodes[i].semi;
            while edge != 0 {
                let (v, next) = incoming[edge as usize - 1];
                semi = semi.min(eval(&mut links, v, i as u32));
                edge = next;
            }
            nodes[i].semi = semi;
            links[i] = (nodes[i].parent, semi);
        }

        // The immediate dominator is the first dominator of the DFS parent
        // at or above the semidominator. Equal consecutive jumps combine with one edge.
        let mut result = vec![usize::MAX; n];
        result[root] = root;
        let mut dom = vec![Jump::default(); nodes.len()];
        dom[1].jump = 1;
        for (i, node) in nodes.iter().enumerate().skip(2) {
            let mut parent = node.parent;
            while parent > node.semi {
                let d = dom[parent as usize];
                parent = if d.jump > node.semi { d.jump } else { d.parent };
            }
            let up = dom[parent as usize];
            let mid = dom[up.jump as usize];
            let (jump, span) = if up.span == mid.span {
                (mid.jump, 1 + up.span * 2)
            } else {
                (parent, 1)
            };
            dom[i] = Jump { parent, jump, span };
            result[node.vertex as usize] = nodes[parent as usize].vertex as usize;
        }
        result
    }
}

#[derive(Default)]
struct Node {
    vertex: u32,
    parent: u32,
    semi: u32,
    incoming: u32,
}

#[derive(Clone, Copy, Default)]
struct Jump {
    parent: u32,
    jump: u32,
    span: u32,
}

// Halve paths, retaining the minimum semidominator along each skipped segment.
fn eval(links: &mut [(u32, u32)], mut v: u32, index: u32) -> u32 {
    let mut best = index;
    while v > index {
        let (parent, value) = links[v as usize];
        if parent <= index {
            return best.min(value);
        }
        let (ancestor, other) = links[parent as usize];
        let minimum = value.min(other);
        links[v as usize] = (ancestor, minimum);
        best = best.min(minimum);
        v = ancestor;
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::{
        Xorshift,
        testutil::{integer_cases, sequence_cases},
    };

    fn check(n: usize, root: usize, edges: &[(usize, usize)]) {
        let mut adj = vec![0u64; n];
        for &(u, v) in edges {
            adj[u] |= 1 << v;
        }
        let reachable = |removed: u64| {
            let mut seen = (1u64 << root) & !removed;
            let mut pending = seen;
            while pending != 0 {
                let v = pending.trailing_zeros() as usize;
                pending &= pending - 1;
                pending |= adj[v] & !seen & !removed;
                seen |= pending;
            }
            seen
        };
        let all = reachable(0);
        let mut dominators = vec![0u64; n];
        for u in 0..n {
            let mut lost = all & !reachable(1 << u);
            while lost != 0 {
                dominators[lost.trailing_zeros() as usize] |= 1 << u;
                lost &= lost - 1;
            }
        }
        let mut expected = vec![usize::MAX; n];
        expected[root] = root;
        for v in 0..n {
            if v != root && all >> v & 1 != 0 {
                let strict = dominators[v] ^ (1 << v);
                expected[v] = dominators.iter().position(|&set| set == strict).unwrap();
            }
        }
        assert_eq!(
            DirectedEdgeListGraph::from_edges(n, edges.iter().copied()).dominator_tree(root),
            expected
        );
    }

    #[test]
    fn immediate_dominators() {
        for n in 1..=4 {
            for mask in 0..1usize << (n * n) {
                let edges: Vec<_> = (0..n * n)
                    .filter(|&i| mask >> i & 1 != 0)
                    .map(|i| (i / n, i % n))
                    .collect();
                for root in 0..n {
                    check(n, root, &edges);
                }
            }
        }
        let mut rng = Xorshift::default();
        for n in integer_cases(2usize..=64) {
            let path: Vec<_> = (1..n).map(|i| (i - 1, i)).collect();
            for arcs in sequence_cases(&mut rng, 0..=n * n - 1, 0..=n * n) {
                let mut edges: Vec<_> = arcs.into_iter().map(|e| (e / n, e % n)).collect();
                check(n, n - 1, &edges);
                edges.extend_from_slice(&path);
                check(n, 0, &edges);
            }
        }
    }
}
