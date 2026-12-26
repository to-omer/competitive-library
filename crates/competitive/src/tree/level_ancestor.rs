use super::UndirectedSparseGraph;

pub struct LevelAncestor {
    nodes: Vec<LadderNode>,
    ladder: Vec<u32>,
}

#[derive(Clone, Copy)]
struct LadderNode {
    depth: u32,
    start: u32,
    index: u32,
    heavy: u32,
}

impl UndirectedSparseGraph {
    pub fn level_ancestor(&self, root: usize) -> LevelAncestor {
        let n = self.vertices_size();
        // Until a vertex is placed, `depth` and `start` hold the number and XOR of its
        // remaining neighbors, and `index` holds its height.
        let mut nodes = vec![
            LadderNode {
                depth: 0,
                start: 0,
                index: 1,
                heavy: 0,
            };
            n
        ];
        for &(u, v) in &self.edges {
            nodes[u].depth += 1;
            nodes[u].start ^= v as u32;
            nodes[v].depth += 1;
            nodes[v].start ^= u as u32;
        }
        nodes[root].depth += 1;

        // Pairs of a leaf and its parent, with a spare slot for an unconditional store.
        let mut queue = vec![(0, 0); n + 1];
        let mut tail = 0;
        for (u, node) in nodes.iter().enumerate() {
            queue[tail] = (u as u32, node.start);
            tail += usize::from(node.depth == 1);
        }
        for i in 0..n - 1 {
            let (u, p) = queue[i];
            let height = nodes[u as usize].index;
            let mut parent = nodes[p as usize];
            parent.depth -= 1;
            parent.start ^= u;
            if parent.index <= height {
                parent.index = height + 1;
                parent.heavy = u;
            }
            nodes[p as usize] = parent;
            queue[tail] = (p, parent.start);
            tail += usize::from(parent.depth == 1);
        }

        let mut ladder = vec![root as u32; nodes[root].index as usize];
        nodes[root].depth = 0;
        nodes[root].index = 0;
        for &(u, p) in queue[..n - 1].iter().rev() {
            let parent = nodes[p as usize];
            let height = nodes[u as usize].index;
            let depth = parent.depth + 1;
            let mut start = parent.start;
            let mut index = parent.index + 1;
            if parent.heavy == u {
                ladder[index as usize] = u;
            } else if height > 1 {
                let end = index as usize;
                let extension = depth.min(3 * height) as usize;
                if extension < depth as usize {
                    let top = nodes[ladder[end - extension] as usize];
                    ladder.extend([top.start, top.index]);
                }
                start = ladder.len() as u32;
                ladder.extend_from_within(end - extension..end);
                index = ladder.len() as u32;
                ladder.resize(ladder.len() + height as usize, u);
            }
            nodes[u as usize] = LadderNode {
                depth,
                start,
                index,
                ..nodes[u as usize]
            };
        }
        LevelAncestor { nodes, ladder }
    }
}

impl LevelAncestor {
    #[inline]
    pub fn la(&self, u: usize, k: usize) -> Option<usize> {
        let LadderNode {
            depth,
            mut start,
            mut index,
            ..
        } = self.nodes[u];
        if (depth as usize) < k {
            return None;
        }
        // A light leaf has no slot of its own in the ladder.
        if k == 0 {
            return Some(u);
        }
        let mut k = k as u32;
        loop {
            let up = index - start;
            if k <= up {
                return Some(self.ladder[(index - k) as usize] as usize);
            }
            k -= up;
            // The two slots before a ladder locate its top vertex.
            let i = start as usize;
            (start, index) = (self.ladder[i - 2], self.ladder[i - 1]);
        }
    }

    #[inline]
    pub fn depth(&self, u: usize) -> usize {
        self.nodes[u].depth as usize
    }
}

#[cfg(test)]
mod tests {
    use crate::{graph::Graph, tools::Xorshift, tree::MixedTree};

    #[test]
    fn test_level_ancestor() {
        let mut rng = Xorshift::default();
        for _ in 0..500 {
            let n = rng.random(1..=200);
            let tree = rng.random(MixedTree(n));
            let root = rng.random(0..n);
            let la = tree.level_ancestor(root);
            let mut parent = vec![None; n];
            let mut stack = vec![(root, None)];
            while let Some((u, p)) = stack.pop() {
                parent[u] = p;
                for a in tree.neighbors(u) {
                    if Some(a.to) != p {
                        stack.push((a.to, Some(u)));
                    }
                }
            }
            for u in 0..n {
                let mut v = Some(u);
                for d in 0..=n {
                    assert_eq!(la.la(u, d), v);
                    v = v.and_then(|x| parent[x]);
                }
            }
        }
    }
}
