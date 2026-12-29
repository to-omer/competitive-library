use super::RootedTree;

/// Ladders for ancestor-only queries. Use TreeJump for arbitrary paths.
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

impl<E> RootedTree<E> {
    pub fn level_ancestor(&self) -> LevelAncestor {
        let root = self.root();
        let n = self.vertices_size();
        let mut nodes = vec![
            LadderNode {
                depth: 0,
                start: 0,
                index: 1,
                heavy: 0,
            };
            n
        ];
        for (u, p) in self.bottom_up() {
            let height = nodes[u].index;
            if nodes[p].index <= height {
                nodes[p].index = height + 1;
                nodes[p].heavy = u as u32;
            }
        }
        let mut ladder = vec![root as u32; nodes[root].index as usize];
        nodes[root].index = 0;
        for (u, p) in self.bottom_up().rev() {
            let parent = nodes[p];
            let height = nodes[u].index;
            let depth = parent.depth + 1;
            let mut start = parent.start;
            let mut index = parent.index + 1;
            if parent.heavy == u as u32 {
                ladder[index as usize] = u as u32;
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
                ladder.resize(ladder.len() + height as usize, u as u32);
            }
            nodes[u] = LadderNode {
                depth,
                start,
                index,
                ..nodes[u]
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
        for n in (1..=200).chain((1..=200).rev()) {
            let tree = rng.random(MixedTree(n));
            let root = rng.random(0..n);
            let la = tree.rooted_tree(root).level_ancestor();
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
                let depth = std::iter::successors(Some(u), |&v| parent[v]).count() - 1;
                assert_eq!(la.depth(u), depth);
                let mut v = Some(u);
                for d in 0..=n {
                    assert_eq!(la.la(u, d), v);
                    v = v.and_then(|x| parent[x]);
                }
            }
        }
    }
}
