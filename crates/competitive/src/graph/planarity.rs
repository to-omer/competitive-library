use super::{SliceSortExt, UndirectedEdgeListGraph, undirected_dfs::UndirectedDfs};

impl UndirectedEdgeListGraph {
    /// Left-right planarity test in O(n + m) time and space.
    /// Parallel edges and self-loops are allowed.
    pub fn is_planar(&self) -> bool {
        let n = self.vertices_size();
        let mut graph = UndirectedDfs::new(n, self.edges().copied());
        let mut path = Vec::with_capacity(n);
        let mut branches = Vec::new();
        let mut conflicts = Conflicts {
            pairs: vec![Pair::default()],
            links: vec![(0, 0)],
        };
        for root in 1..=n as u32 {
            let Ok(mut neighbors) = graph.visit(root, 0, 1) else {
                continue;
            };
            let mut u = root;
            let mut start = 0;
            loop {
                let depth = path.len() as u32 + 1;
                if let Some(v) = graph.next(&mut neighbors) {
                    match graph.visit(v, u, depth + 1) {
                        Ok(next) => {
                            path.push((u, neighbors, start));
                            (u, neighbors, start) = (v, next, branches.len());
                        }
                        Err(d) if d < depth => branches.push((d, 0)),
                        Err(_) => {}
                    }
                } else {
                    // Each branch keeps its lowest return separate from its conflict stack.
                    let outgoing = &mut branches[start..];
                    // On ties a branch with no higher returns must precede those with constraints.
                    outgoing
                        .radix_sort_by_key(|&(low, top)| 2 * u64::from(low) + u64::from(top != 0));
                    if let Some((&(low, mut top), rest)) = outgoing.split_first() {
                        for &(next_low, next) in rest {
                            let Some(merged) = conflicts.merge(top, next, low, next_low) else {
                                return false;
                            };
                            top = merged;
                        }
                        branches.truncate(start);
                        if low < depth - 1 {
                            branches.push((low, conflicts.trim(top, depth - 1)));
                        }
                    }
                    let Some(frame) = path.pop() else { break };
                    (u, neighbors, start) = frame;
                }
            }
        }
        true
    }
}

// A pair can flip as a unit. Each side links return depths from deepest to shallowest.
#[derive(Clone, Copy, Default)]
struct Pair {
    sides: [Side; 2],
    prev: u32,
}

#[derive(Clone, Copy, Default)]
struct Side {
    head: u32,
    tail: u32,
}

struct Conflicts {
    pairs: Vec<Pair>,
    links: Vec<(u32, u32)>,
}

impl Conflicts {
    fn merge(&mut self, mut top: u32, mut next: u32, low: u32, next_low: u32) -> Option<u32> {
        let mut sides = [Side::default(); 2];
        // All returns above the next branch's minimum must be on the same side
        // within that branch, and on the opposite side in the old stack.
        while next != 0 {
            let pair = self.pairs[next as usize];
            if pair.sides.iter().all(|s| s.head != 0) {
                return None;
            }
            for side in pair.sides {
                sides[1].append(side, &mut self.links);
            }
            next = pair.prev;
        }
        if next_low > low {
            let id = self.links.len() as u32;
            self.links.push((next_low, 0));
            sides[1].append(Side { head: id, tail: id }, &mut self.links);
        }
        while top != 0 {
            let Pair {
                sides: [a, b],
                prev,
            } = self.pairs[top as usize];
            let hit = |s: Side| self.links[s.head as usize].0 > next_low;
            let (left, right) = match (hit(a), hit(b)) {
                (false, false) => break,
                (true, true) => return None,
                (true, false) => (a, b),
                (false, true) => (b, a),
            };
            sides[0].append(left, &mut self.links);
            sides[1].append(right, &mut self.links);
            top = prev;
        }
        if sides.iter().any(|s| s.head != 0) {
            self.pairs.push(Pair { sides, prev: top });
            top = self.pairs.len() as u32 - 1;
        }
        Some(top)
    }

    fn trim(&mut self, mut top: u32, parent_depth: u32) -> u32 {
        while top != 0 {
            let pair = &mut self.pairs[top as usize];
            for side in &mut pair.sides {
                while self.links[side.head as usize].0 >= parent_depth {
                    side.head = self.links[side.head as usize].1;
                }
            }
            if pair.sides.iter().any(|s| s.head != 0) {
                break;
            }
            top = pair.prev;
        }
        top
    }
}

impl Side {
    fn append(&mut self, other: Side, links: &mut [(u32, u32)]) {
        if self.head == 0 {
            *self = other;
        } else if other.head != 0 {
            links[self.tail as usize].1 = other.head;
            self.tail = other.tail;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::Xorshift;

    // Search for K5 and K3,3 minors by contracting every possible edge.
    fn forbidden(adj: [u8; 8], vertices: u8) -> bool {
        if vertices.count_ones() <= 5 {
            return adj.iter().filter(|row| row.count_ones() == 4).count() == 5;
        }
        for i in 0..8 {
            for j in 0..i {
                for k in 0..j {
                    if (adj[i] & adj[j] & adj[k]).count_ones() >= 3 {
                        return true;
                    }
                }
            }
        }
        for i in 0..8 {
            if vertices >> i & 1 != 0 && adj[i] == 0 {
                return forbidden(adj, vertices ^ (1 << i));
            }
            for j in 0..i {
                if adj[i] >> j & 1 == 0 {
                    continue;
                }
                let mut next = adj;
                let merged = (adj[i] | adj[j]) & !(1 << i | 1 << j);
                next[j] = merged;
                next[i] = 0;
                for (v, row) in next.iter_mut().enumerate() {
                    *row &= !(1 << i);
                    if merged >> v & 1 != 0 {
                        *row |= 1 << j;
                    }
                }
                if forbidden(next, vertices ^ (1 << i)) {
                    return true;
                }
            }
        }
        false
    }

    #[test]
    fn planarity() {
        let mut rng = Xorshift::default();
        for n in 0..=8 {
            let mut pairs: Vec<_> = (0..n).flat_map(|i| (0..i).map(move |j| (i, j))).collect();
            let count = 1usize << pairs.len();
            let trials = if n <= 6 { count } else { 7500 };
            for mask in 0..trials {
                let mask = if n <= 6 {
                    mask
                } else {
                    rng.shuffle(&mut pairs);
                    rng.random(0..count)
                };
                let mut adj = [0; 8];
                let mut edges = Vec::new();
                for (bit, &(u, v)) in pairs.iter().enumerate() {
                    if mask >> bit & 1 != 0 {
                        adj[u] |= 1 << v;
                        adj[v] |= 1 << u;
                        edges.push((u, v));
                    }
                }
                if n > 6 {
                    edges.extend_from_within(..edges.len() / 2);
                    edges.push((0, 0));
                }
                let expected = !forbidden(adj, ((1usize << n) - 1) as u8);
                assert_eq!(
                    UndirectedEdgeListGraph::from_edges(n, edges.iter().copied()).is_planar(),
                    expected,
                    "{edges:?}"
                );
            }
        }
    }
}
