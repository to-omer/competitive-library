use super::RootedTree;
use std::ops::Range;

/// BFS positions and subtree intervals at a given absolute depth.
#[derive(Clone, Debug)]
pub struct BfsNumbering {
    nodes: Vec<Node>,
    order: Vec<u32>,
    preorder: Vec<u32>,
    levels: Vec<u32>,
}

impl<E> RootedTree<E> {
    pub fn bfs_numbering(&self) -> BfsNumbering {
        let n = self.vertices_size();
        let dfs = self.dfs_preorder();
        let mut nodes = vec![Node::default(); n];
        let mut levels = vec![1u32];
        for (v, p) in self.bottom_up().rev() {
            let d = nodes[p].depth + 1;
            nodes[v].depth = d;
            if levels.len() <= d as usize {
                levels.push(0);
            }
            levels[d as usize] += 1;
        }
        for i in 1..levels.len() {
            levels[i] += levels[i - 1];
        }
        let mut preorder = vec![0; n];
        let mut order = vec![0; n];
        // Stable counting sort keeps the descendants contiguous within each level.
        for &v in dfs.dfs_order().iter().rev() {
            let node = &mut nodes[v];
            let range = dfs.subtree_range(v);
            node.start = range.start as u32;
            node.end = range.end as u32;
            let i = &mut levels[node.depth as usize];
            *i -= 1;
            node.index = *i;
            order[*i as usize] = v as u32;
            preorder[*i as usize] = node.start;
        }
        levels.push(n as u32);
        BfsNumbering {
            nodes,
            order,
            preorder,
            levels,
        }
    }
}

impl BfsNumbering {
    pub fn index(&self, v: usize) -> usize {
        self.nodes[v].index as usize
    }

    pub fn vertex(&self, index: usize) -> usize {
        self.order[index] as usize
    }

    pub fn depth(&self, v: usize) -> usize {
        self.nodes[v].depth as usize
    }

    /// BFS indices of descendants of `v` at distance `depth` from the root, including `v` itself.
    pub fn subtree_range(&self, v: usize, depth: usize) -> Range<usize> {
        if depth >= self.levels.len() - 1 {
            return 0..0;
        }
        let node = self.nodes[v];
        let base = self.levels[depth] as usize;
        let level = &self.preorder[base..self.levels[depth + 1] as usize];
        let l = level.partition_point(|&i| i < node.start);
        let r = level.partition_point(|&i| i < node.end);
        base + l..base + r
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct Node {
    start: u32,
    end: u32,
    depth: u32,
    index: u32,
}

#[cfg(test)]
mod tests {
    use crate::{
        graph::Graph,
        tools::{Xorshift, testutil::for_each_tree},
    };

    #[test]
    fn bfs_intervals() {
        let mut rng = Xorshift::default();
        for_each_tree(80, |g| {
            let n = g.vertices_size();
            let root = rng.random(0..n);
            let bfs = g.rooted_tree(root).bfs_numbering();
            let mut queue = vec![root];
            let mut parent = vec![!0; n];
            let mut depth = vec![0; n];
            for i in 0..n {
                let u = queue[i];
                for a in g.neighbors(u) {
                    if a.to != parent[u] {
                        parent[a.to] = u;
                        depth[a.to] = depth[u] + 1;
                        queue.push(a.to);
                    }
                }
            }
            for i in 0..n {
                let v = bfs.vertex(i);
                assert_eq!(bfs.index(v), i);
                assert_eq!(bfs.depth(v), depth[queue[i]]);
                assert_eq!(bfs.depth(v), depth[v]);
                if i >= 2 {
                    let prev = bfs.vertex(i - 1);
                    assert!(bfs.index(parent[prev]) <= bfs.index(parent[v]));
                }
                let mut expected = vec![vec![]; n + 1];
                let mut descendants = vec![false; n];
                descendants[v] = true;
                for j in 0..n {
                    let u = bfs.vertex(j);
                    if u != root && descendants[parent[u]] {
                        descendants[u] = true;
                    }
                    if descendants[u] {
                        expected[depth[u]].push(j);
                    }
                }
                assert!(bfs.subtree_range(v, usize::MAX).is_empty());
                for (d, indices) in expected.into_iter().enumerate() {
                    assert!(bfs.subtree_range(v, d).eq(indices));
                }
            }
        });
    }
}
