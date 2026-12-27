use super::{AbelianGroup, DirectedEdgeListGraph};

impl DirectedEdgeListGraph {
    /// Returns the total weight and parents of a minimum arborescence directed away
    /// from `root`, or `None` if some vertex is unreachable. The root is its own parent.
    /// Sums and differences of the weights must fit.
    pub fn minimum_spanning_arborescence<G, F>(
        &self,
        root: usize,
        weight: F,
    ) -> Option<(G::T, Vec<usize>)>
    where
        G: AbelianGroup<T: Ord>,
        F: Fn(usize) -> G::T,
    {
        let n = self.vertices_size();
        let mut incoming = vec![(G::unit(), NONE, NONE); n];
        let mut edges = Vec::with_capacity(self.edges_size().saturating_sub(n - 1));
        for (id, &(u, v)) in self.edges().enumerate() {
            if u == v || v == root {
                continue;
            }
            let (cost, from, head) = &mut incoming[v];
            let mut w = weight(id);
            let mut src = u as u32;
            if *from == NONE {
                *from = src;
                *cost = w;
                continue;
            }
            if w < *cost {
                std::mem::swap(cost, &mut w);
                std::mem::swap(from, &mut src);
            }
            edges.push(Edge {
                weight: w,
                from: src,
                to: v as u32,
                next: *head,
                child: NONE,
            });
            *head = (edges.len() - 1) as u32;
        }

        incoming[root].1 = root as u32;
        let mut total = G::unit();
        let mut state = Vec::with_capacity(n);
        let mut tree = Vec::with_capacity(n);
        for (i, (cost, from, _)) in incoming.iter_mut().enumerate() {
            if *from == NONE {
                return None;
            }
            G::operate_assign(&mut total, cost);
            tree.push(*from as usize);
            state.push(State {
                parent: *from,
                seen: n as u32,
            });
            // Once the parent is saved, its slot identifies the node in the contraction tree.
            *from = i as u32;
        }
        state[root].seen = root as u32;

        let mut outer = vec![0; n * 2];
        let mut changes = Vec::new();
        let mut cycle = Vec::new();
        for start in 0..n as u32 {
            if state[start as usize].seen != n as u32 {
                continue;
            }
            let mut v = start;
            loop {
                v = find(&mut state, v);
                let current = &mut state[v as usize];
                if current.seen == n as u32 {
                    current.seen = start;
                    v = current.parent;
                    continue;
                }
                if current.seen != start {
                    break;
                }

                let id = (n + changes.len()) as u32;
                let mut u = v;
                loop {
                    cycle.push(u);
                    let cur = &mut state[u as usize];
                    outer[incoming[u as usize].1 as usize] = id;
                    let parent = cur.parent;
                    if u != v {
                        cur.parent = v;
                        cur.seen = NONE;
                    }
                    u = find(&mut state, parent);
                    if u == v {
                        break;
                    }
                }

                let e = enter_cycle::<G>(&cycle, &mut state, &incoming, &mut edges)?;
                cycle.clear();
                let edge = &edges[e as usize];
                incoming[v as usize] = (G::unit(), id, edge.child);
                G::operate_assign(&mut total, &edge.weight);
                changes.push((edge.from, edge.to));
                state[v as usize].parent = edge.from;
                v = edge.from;
            }
        }

        // An entering edge replaces every selected edge along the path from
        // its original target to the contracted cycle.
        for (i, (from, to)) in changes.into_iter().enumerate().rev() {
            let id = n + i;
            if outer[id] != NONE {
                tree[to as usize] = from as usize;
                let mut u = to as usize;
                while u != id {
                    u = std::mem::replace(&mut outer[u], NONE) as usize;
                }
            }
        }
        Some((total, tree))
    }
}

const NONE: u32 = u32::MAX;

struct State {
    parent: u32,
    // NONE marks a contracted vertex whose parent points to its representative.
    seen: u32,
}

fn find(state: &mut [State], mut v: u32) -> u32 {
    while state[v as usize].seen == NONE {
        let next = state[v as usize].parent;
        if state[next as usize].seen != NONE {
            return next;
        }
        state[v as usize].parent = state[next as usize].parent;
        v = state[v as usize].parent;
    }
    v
}

struct Edge<T> {
    weight: T,
    from: u32,
    to: u32,
    next: u32,
    child: u32,
}

// Only vertices on cycles need a heap. The surviving roots are combined
// as in a pairing heap's delete-min.
fn enter_cycle<G>(
    cycle: &[u32],
    state: &mut [State],
    incoming: &[(G::T, u32, u32)],
    edges: &mut [Edge<G::T>],
) -> Option<u32>
where
    G: AbelianGroup<T: Ord>,
{
    let mut first = NONE;
    let mut pairs = NONE;
    for &u in cycle {
        let (ref cost, _, mut e) = incoming[u as usize];
        while e != NONE {
            let edge = &edges[e as usize];
            let mut next = edge.next;
            if find(state, edge.from) == cycle[0] {
                // Expose the children of an internal edge at the same weight offset.
                let mut child = edge.child;
                while child != NONE {
                    let w = G::operate(&edges[child as usize].weight, &edges[e as usize].weight);
                    let c = &mut edges[child as usize];
                    c.weight = w;
                    let sibling = c.next;
                    c.next = next;
                    next = child;
                    child = sibling;
                }
            } else {
                G::rinv_operate_assign(&mut edges[e as usize].weight, cost);
                if first == NONE {
                    first = e;
                } else {
                    let pair = meld::<G>(edges, first, e);
                    edges[pair as usize].next = pairs;
                    pairs = pair;
                    first = NONE;
                }
            }
            e = next;
        }
    }
    while pairs != NONE {
        let next = edges[pairs as usize].next;
        first = meld::<G>(edges, first, pairs);
        pairs = next;
    }
    (first != NONE).then_some(first)
}

// Each child's weight is relative to its parent. Removing the minimum
// therefore subtracts it from every remaining candidate.
fn meld<G>(edges: &mut [Edge<G::T>], mut a: u32, mut b: u32) -> u32
where
    G: AbelianGroup<T: Ord>,
{
    if a == NONE || b == NONE {
        return a.min(b);
    }
    if edges[b as usize].weight < edges[a as usize].weight {
        std::mem::swap(&mut a, &mut b);
    }
    edges[b as usize].weight =
        G::rinv_operate(&edges[b as usize].weight, &edges[a as usize].weight);
    edges[b as usize].next = edges[a as usize].child;
    edges[a as usize].child = b;
    a
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{algebra::AdditiveOperation, tools::Xorshift};

    fn check(n: usize, root: usize, edges: &[(usize, usize, i64)]) {
        let mut dp = vec![i64::MAX; 1 << n];
        dp[1 << root] = 0;
        for mask in 1..1 << n {
            if dp[mask] == i64::MAX {
                continue;
            }
            for &(u, v, w) in edges {
                if mask >> u & 1 != 0 && mask >> v & 1 == 0 {
                    let next = mask | (1 << v);
                    dp[next] = dp[next].min(dp[mask] + w);
                }
            }
        }
        let graph = DirectedEdgeListGraph::from_edges(n, edges.iter().map(|&(u, v, _)| (u, v)));
        let res =
            graph.minimum_spanning_arborescence::<AdditiveOperation<_>, _>(root, |i| edges[i].2);
        let expected = dp[dp.len() - 1];
        if expected == i64::MAX {
            assert!(res.is_none());
            return;
        }
        let (total, parent) = res.unwrap();
        assert_eq!(total, expected);
        assert_eq!(parent.len(), n);
        assert_eq!(parent[root], root);
        let mut cost = 0;
        for v in 0..n {
            if v == root {
                continue;
            }
            cost += edges
                .iter()
                .filter_map(|&(a, b, w)| (a == parent[v] && b == v).then_some(w))
                .min()
                .unwrap();
            let mut u = v;
            for _ in 1..n {
                u = parent[u];
            }
            assert_eq!(u, root);
        }
        assert_eq!(cost, total);
    }

    #[test]
    fn minimum_spanning_arborescence() {
        let mut rng = Xorshift::default();
        for n in 1..=12 {
            let mut edges = vec![(0, n - 1, 1 << 40), (n - 1, n - 1, -10)];
            for v in 2..n {
                edges.extend([(v - 1, v, -1), (v, v - 1, 0), (v, v - 1, 1)]);
            }
            check(n, 0, &edges);
            for m in [n - 1, n, n * 2, n * 4, n * n] {
                for _ in 0..250 {
                    let root = rng.random(0..n);
                    let edges: Vec<_> = rng.random_iter((0..n, 0..n, -5..=5)).take(m).collect();
                    check(n, root, &edges);
                }
            }
        }
    }
}
