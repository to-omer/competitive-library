/// Path jumps on a static tree. Use `HeavyLightDecomposition` to also fold paths.
#[derive(Clone, Debug)]
pub struct TreeJump {
    nodes: Vec<Node>,
    order: Vec<u32>,
    chains: Vec<(u32, u32)>,
}

#[derive(Clone, Copy, Debug, Default)]
struct Node {
    depth: u32,
    chain: u32,
    base: u32,
    mask: u32,
}

impl TreeJump {
    /// Builds the index from the undirected edges of a tree on `0..n`.
    pub fn from_edges<I>(n: usize, edges: I) -> Self
    where
        I: IntoIterator<Item = (usize, usize)>,
    {
        #[derive(Clone, Copy)]
        struct Subtree {
            degree: u32,
            xor: u32,
            size: u32,
            heavy: u32,
        }

        let mut sub = vec![
            Subtree {
                degree: 0,
                xor: 0,
                size: 1,
                heavy: n as u32,
            };
            n
        ];
        for (u, v) in edges {
            sub[u].degree += 1;
            sub[u].xor ^= v as u32;
            sub[v].degree += 1;
            sub[v].xor ^= u as u32;
        }

        // Record the only remaining neighbor when each leaf enters the
        // queue. The last vertex is the root; its neighbor is never read.
        // The spare slot permits an unconditional store after it is queued.
        let mut queue = vec![(0, 0); n + 1];
        let mut tail = 0;
        for (u, s) in sub.iter().enumerate() {
            queue[tail] = (u as u32, s.xor);
            tail += usize::from(s.degree <= 1);
        }
        for i in 0..n - 1 {
            let (u, p) = queue[i];
            let child = sub[u as usize];
            let mut parent = sub[p as usize];
            parent.degree -= 1;
            parent.xor ^= u;
            parent.size += child.size;
            if child.size > u32::BITS
                && (parent.heavy == n as u32 || sub[parent.heavy as usize].size < child.size)
            {
                parent.heavy = u;
            }
            sub[p as usize] = parent;
            queue[tail] = (p, parent.xor);
            tail += usize::from(parent.degree == 1);
        }

        let mut nodes = vec![Node::default(); n];
        let mut order = vec![0; n];
        let root = queue[n - 1].0;
        order[0] = root;
        nodes[root as usize].depth = 1;
        let mut chains = vec![(1, 0), (u32::MAX, 0)];
        for &(u, p) in queue[..n - 1].iter().rev() {
            let child = sub[u as usize];
            let p = p as usize;
            let parent = nodes[p];
            let depth = parent.depth + 1;
            // After visiting a vertex, size is the exclusive end of the
            // unassigned part of its preorder range. Light children take
            // space from the right, leaving the next slot for the heavy child.
            let pos = if sub[p].heavy == u {
                parent.base + 1
            } else {
                sub[p].size -= child.size;
                sub[p].size
            };
            sub[u as usize].size = pos + child.size;
            order[pos as usize] = u;
            let mut chain = parent.chain;
            let mut base = pos;
            let mut mask = 0;
            if child.size <= u32::BITS {
                // Within a small subtree, one bit per preorder position
                // records the entire path from its root to this vertex.
                if parent.mask != 0 {
                    base = parent.base;
                }
                mask = parent.mask | (1 << (pos - base));
            } else if sub[p].heavy != u {
                chain = chains.len() as u32;
                let mut i = parent.chain as usize;
                while chains[i].0 != u32::MAX {
                    chains.push(chains[i]);
                    i += 1;
                }
                chains.push((depth, pos));
                chains.push((u32::MAX, 0));
            }
            nodes[u as usize] = Node {
                depth,
                chain,
                base,
                mask,
            };
        }
        Self {
            nodes,
            order,
            chains,
        }
    }

    /// The vertex `k` edges from `u` on the path to `v`, or `None` past `v`.
    #[inline]
    pub fn jump(&self, u: usize, v: usize, k: usize) -> Option<usize> {
        let x = self.nodes[u];
        let y = self.nodes[v];
        let dx = x.depth - x.mask.count_ones();
        let dy = y.depth - y.mask.count_ones();
        let mut common = dx.min(dy);
        if x.chain != y.chain {
            // The first differing chain heads bound the shared path.
            let mut i = x.chain as usize + 1;
            let mut j = y.chain as usize + 1;
            while self.chains[i] == self.chains[j] {
                i += 1;
                j += 1;
            }
            common = common.min(self.chains[i].0.min(self.chains[j].0) - 1);
        } else if x.base == y.base {
            common += (x.mask & y.mask).count_ones();
        }
        let up = (x.depth - common) as usize;
        if k > up + (y.depth - common) as usize {
            return None;
        }
        let (node, boundary) = if k <= up { (x, dx) } else { (y, dy) };
        let depth = common + k.abs_diff(up) as u32;
        let pos = if depth > boundary {
            let mut mask = node.mask;
            for _ in 1..depth - boundary {
                mask &= mask - 1;
            }
            node.base + mask.trailing_zeros()
        } else {
            let mut i = node.chain as usize;
            while self.chains[i + 1].0 <= depth {
                i += 1;
            }
            let (head, pos) = self.chains[i];
            pos + (depth - head)
        };
        Some(self.order[pos as usize] as usize)
    }
}

#[cfg(test)]
mod tests {
    use super::TreeJump;
    use crate::{
        graph::{Graph, UndirectedSparseGraph},
        tools::{Xorshift, testutil::sample_usize},
        tree::{MixedTree, PathTree, StarTree},
    };

    fn check(g: UndirectedSparseGraph) {
        let n = g.vertices_size();
        let tree = TreeJump::from_edges(n, g.edges.iter().copied());
        let mut parent = vec![0; n];
        let mut order = Vec::with_capacity(n);
        for target in 0..n {
            order.clear();
            order.push(target);
            parent[target] = target;
            for i in 0..n {
                let v = order[i];
                for a in g.neighbors(v) {
                    if a.to != parent[v] {
                        parent[a.to] = v;
                        order.push(a.to);
                    }
                }
            }
            for u in 0..n {
                let mut v = u;
                let mut k = 0;
                while v != target {
                    assert_eq!(tree.jump(u, target, k), Some(v));
                    v = parent[v];
                    k += 1;
                }
                assert_eq!(tree.jump(u, target, k), Some(target));
                assert_eq!(tree.jump(u, target, k + 1), None);
                assert_eq!(tree.jump(u, target, usize::MAX), None);
            }
        }
    }

    #[test]
    fn jump_on_path() {
        let mut rng = Xorshift::default();
        for n in [1, 2, 63, 64, 65, 66, 67, 129, 255] {
            check(rng.random(PathTree(n)));
            check(rng.random(StarTree(n)));
        }
        for n in [127, 255, 511] {
            let edges = (1..n).map(|i| ((i - 1) / 2, i)).collect();
            check(UndirectedSparseGraph::from_edges(n, edges));
        }
        for n in sample_usize(&mut rng, 8, 1..=192, 80) {
            check(rng.random(MixedTree(n)));
        }
    }
}
