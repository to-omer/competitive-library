use super::RootedTree;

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

impl<E> RootedTree<E> {
    pub fn tree_jump(&self) -> TreeJump {
        #[derive(Clone, Copy)]
        struct Subtree {
            size: u32,
            heavy: u32,
        }
        let n = self.vertices_size();
        let mut nodes = vec![Node::default(); n];
        let mut order = vec![0; n];
        let root = self.root() as u32;
        order[0] = root;
        nodes[root as usize].depth = 1;
        // If every vertex fits in one path mask, no chain boundaries are needed.
        if n <= u32::BITS as usize {
            nodes[root as usize].mask = 1;
            for (i, (v, p)) in self.bottom_up().rev().enumerate() {
                order[i + 1] = v as u32;
                nodes[v].depth = nodes[p].depth + 1;
                nodes[v].mask = nodes[p].mask | 1 << (i + 1);
            }
            return TreeJump {
                nodes,
                order,
                chains: Vec::new(),
            };
        }
        let mut sub = vec![
            Subtree {
                size: 1,
                heavy: n as u32
            };
            n
        ];
        for (u, p) in self.bottom_up() {
            let size = sub[u].size;
            sub[p].size += size;
            let h = sub[p].heavy as usize;
            if size > u32::BITS && (h == n || sub[h].size < size) {
                sub[p].heavy = u as u32;
            }
        }

        let mut chains = vec![(1, 0), (u32::MAX, 0)];
        for (u, p) in self.bottom_up().rev() {
            let child = sub[u];
            let parent = nodes[p];
            let depth = parent.depth + 1;
            // After visiting a vertex, size is the exclusive end of the
            // unassigned part of its preorder range. Light children take
            // space from the right, leaving the next slot for the heavy child.
            let pos = if sub[p].heavy == u as u32 {
                parent.base + 1
            } else {
                sub[p].size -= child.size;
                sub[p].size
            };
            sub[u].size = pos + child.size;
            order[pos as usize] = u as u32;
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
            } else if sub[p].heavy != u as u32 {
                chain = chains.len() as u32;
                let mut i = parent.chain as usize;
                while chains[i].0 != u32::MAX {
                    chains.push(chains[i]);
                    i += 1;
                }
                chains.push((depth, pos));
                chains.push((u32::MAX, 0));
            }
            nodes[u] = Node {
                depth,
                chain,
                base,
                mask,
            };
        }
        TreeJump {
            nodes,
            order,
            chains,
        }
    }
}

impl TreeJump {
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
    use crate::{
        graph::{Graph, UndirectedSparseGraph},
        tools::{Xorshift, testutil::sample_usize},
        tree::{MixedTree, PathTree, RootedTree, StarTree},
    };

    fn check(g: UndirectedSparseGraph, root: Option<usize>) {
        let n = g.vertices_size();
        let edges = g.edges.iter().copied();
        let tree = match root {
            Some(v) => RootedTree::from_edges(n, v, edges),
            None => RootedTree::from_edges_at_center(n, edges),
        }
        .tree_jump();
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
        for n in [1, 2, 31, 32, 33, 63, 64, 65, 66, 67, 129, 255] {
            check(rng.random(PathTree(n)), None);
            if n > 2 {
                check(rng.random(StarTree(n)), None);
            }
        }
        for n in [31, 32, 33] {
            check(rng.random(PathTree(n)), Some(0));
        }
        for n in [127, 255, 511] {
            let edges = (1..n).map(|i| ((i - 1) / 2, i)).collect();
            check(UndirectedSparseGraph::from_edges(n, edges), None);
        }
        for n in sample_usize(&mut rng, 8, 3..=192, 40) {
            check(rng.random(MixedTree(n)), None);
        }
    }
}
