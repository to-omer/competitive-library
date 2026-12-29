use super::{MapAgg, PathFoldLinkCutTree, ReversibleMapMonoid, avl_rope::AvlRope, prefetch_block};

/// Point assignments and ordered path products on a tree with edge replacements.
/// Uses a reversible sequence when all replacements preserve a common path
/// with short fixed branches, and a link-cut tree otherwise.
pub struct OfflineDynamicTreePathFold<L>
where
    L: ReversibleMapMonoid,
{
    values: Vec<L::Key>,
    edges: Vec<(usize, usize)>,
    changes: Vec<Change<L::Key>>,
}

impl<L> OfflineDynamicTreePathFold<L>
where
    L: ReversibleMapMonoid,
{
    /// The edges must form a tree over the vertices in iteration order.
    pub fn from_edges<T, E>(values: T, edges: E) -> Self
    where
        T: IntoIterator<Item = L::Key>,
        E: IntoIterator<Item = (usize, usize)>,
    {
        Self {
            values: values.into_iter().collect(),
            edges: edges.into_iter().collect(),
            changes: Vec::new(),
        }
    }

    pub fn set(&mut self, u: usize, value: L::Key) {
        self.changes.push(Change::Set(u as u32, value));
    }

    /// Replaces (u, v) by (w, x). The resulting graph must still be a tree.
    pub fn relink(&mut self, u: usize, v: usize, w: usize, x: usize) {
        self.changes
            .push(Change::Relink(u as u32, v as u32, w as u32, x as u32));
    }

    pub fn push_fold_path(&mut self, u: usize, v: usize) {
        self.changes.push(Change::Fold(u as u32, v as u32));
    }

    /// Returns the products on the inclusive paths from u to v in query order.
    pub fn solve(mut self) -> Vec<MapAgg<L>> {
        let mut answers = Vec::new();
        let Some(Core {
            order,
            parent,
            depth,
        }) = self.path_core()
        else {
            let mut tree = PathFoldLinkCutTree::<L>::from_edges(self.values, &self.edges);
            for change in self.changes {
                match change {
                    Change::Relink(u, v, w, x) => {
                        tree.relink(u as usize, v as usize, w as usize, x as usize)
                    }
                    Change::Set(u, value) => tree.set(u as usize, value),
                    Change::Fold(u, v) => answers.push(tree.fold_path(u as usize, v as usize)),
                }
            }
            return answers;
        };

        let mut path = Path::<L>::new(&order, &self.values);
        let mut changes = self.changes.into_iter();
        while let Some(change) = changes.next() {
            if let Some(next) = changes.as_slice().get(1) {
                let ends = match *next {
                    Change::Set(u, _) => [u, u],
                    Change::Fold(u, v) | Change::Relink(u, v, ..) => [u, v],
                };
                for u in ends {
                    let i = path.pos[u as usize] as usize;
                    prefetch_block(&path.leaf[i]);
                    prefetch_block(&path.values[i]);
                }
            }
            match change {
                Change::Relink(u, v, w, x) => {
                    path.relink(u as usize, v as usize, w as usize, x as usize)
                }
                Change::Set(u, value) => {
                    let u = u as usize;
                    if depth[u] == 0 {
                        path.set(u, &value);
                    } else {
                        self.values[u] = value;
                    }
                }
                Change::Fold(u, v) => {
                    let (mut u, mut v) = (u as usize, v as usize);
                    let mut left = L::agg_unit();
                    let mut right = L::agg_unit();
                    while u != v && (depth[u] != 0 || depth[v] != 0) {
                        if depth[u] >= depth[v] {
                            left = L::agg_operate_key(&left, &self.values[u]);
                            u = parent[u] as usize;
                        } else {
                            right = L::agg_operate_key(&right, &self.values[v]);
                            v = parent[v] as usize;
                        }
                    }
                    L::toggle(&mut right);
                    let mid = if depth[u] != 0 {
                        L::single_agg(&self.values[u])
                    } else {
                        path.fold(u, v)
                    };
                    answers.push(L::agg_operate(&L::agg_operate(&left, &mid), &right));
                }
            }
        }
        answers
    }

    fn path_core(&self) -> Option<Core> {
        let n = self.values.len();
        let mut keep = vec![false; n];
        for change in &self.changes {
            if let &Change::Relink(u, v, w, x) = change {
                for i in [u, v, w, x] {
                    keep[i as usize] = true;
                }
            }
        }
        let mut degree = vec![0u32; n];
        let mut neighbor = vec![0u32; n];
        for &(u, v) in &self.edges {
            degree[u] += 1;
            degree[v] += 1;
            neighbor[u] ^= v as u32;
            neighbor[v] ^= u as u32;
        }
        let mut removed: Vec<_> = (0..n).filter(|&u| !keep[u] && degree[u] == 1).collect();
        let mut i = 0;
        while i < removed.len() {
            let u = removed[i];
            if degree[u] == 0 {
                return None;
            }
            let p = neighbor[u] as usize;
            degree[u] = 0;
            degree[p] -= 1;
            neighbor[p] ^= u as u32;
            if !keep[p] && degree[p] == 1 {
                removed.push(p);
            }
            i += 1;
        }
        let len = n - removed.len();
        // There are 2*len-1 nodes, with two low bits reserved in parent links.
        if len > 1 << 29 || degree.iter().any(|&d| d > 2) {
            return None;
        }
        let mut u = degree.iter().position(|&d| d == 1)?;
        let mut prev = 0;
        let mut order = Vec::with_capacity(len);
        for _ in 0..len {
            order.push(u);
            (prev, u) = (u, neighbor[u] as usize ^ prev);
        }
        for change in &self.changes {
            if let &Change::Relink(u, v, w, x) = change {
                let (u, v, w, x) = (u as usize, v as usize, w as usize, x as usize);
                degree[u] -= 1;
                degree[v] -= 1;
                degree[w] += 1;
                degree[x] += 1;
                if degree[w] > 2 || degree[x] > 2 {
                    return None;
                }
            }
        }
        // A removed vertex retains just its parent in the XOR of its neighbors.
        let mut depth = vec![0; n];
        // Walking either fixed branch must take logarithmic time.
        for &v in removed.iter().rev() {
            depth[v] = depth[neighbor[v] as usize] + 1;
            if depth[v] > n.ilog2() + 1 {
                return None;
            }
        }
        Some(Core {
            order,
            parent: neighbor,
            depth,
        })
    }
}

enum Change<T> {
    Relink(u32, u32, u32, u32),
    Set(u32, T),
    Fold(u32, u32),
}

struct Core {
    order: Vec<usize>,
    parent: Vec<u32>,
    depth: Vec<u32>,
}

struct Path<L>
where
    L: ReversibleMapMonoid,
{
    nodes: Vec<Node<MapAgg<L>>>,
    values: Vec<MapAgg<L>>,
    pos: Vec<u32>,
    leaf: Vec<u32>,
    ends: [usize; 2],
    steps: [Vec<u32>; 2],
}

struct Node<T> {
    // A leaf stores the half-open range of an uncut block in the initial order.
    children: [u32; 2],
    agg: T,
    // The two low bits encode the child side and traversal direction.
    link: u32,
    height: u32,
}

impl<L> Path<L>
where
    L: ReversibleMapMonoid,
{
    fn new(order: &[usize], values: &[L::Key]) -> Self {
        let mut pos = vec![0; values.len()];
        let values = order
            .iter()
            .enumerate()
            .map(|(i, &u)| {
                pos[u] = i as u32;
                L::single_agg(&values[u])
            })
            .collect();
        let mut path = Self {
            nodes: Vec::with_capacity(2 * order.len()),
            values,
            pos,
            leaf: vec![0; order.len()],
            ends: [order[0], order[order.len() - 1]],
            steps: [Vec::new(), Vec::new()],
        };
        path.alloc();
        path.build(0, order.len());
        path
    }

    fn alloc(&mut self) -> u32 {
        let id = self.nodes.len() as u32;
        self.nodes.push(Node {
            children: [0; 2],
            agg: L::agg_unit(),
            height: 0,
            link: 0,
        });
        id
    }

    fn build(&mut self, l: usize, r: usize) -> u32 {
        let id = self.alloc();
        if r - l <= 16 {
            return self.block(id, l, r);
        }
        let m = (l + r) / 2;
        let left = self.build(l, m);
        let right = self.build(m, r);
        self.branch(id, left, right)
    }

    fn block(&mut self, id: u32, l: usize, r: usize) -> u32 {
        self.leaf[l..r].fill(id);
        let agg = self.segment(l, r);
        let node = &mut self.nodes[id as usize];
        node.children = [l as u32, r as u32];
        node.agg = agg;
        id * 2
    }

    fn segment(&self, l: usize, r: usize) -> MapAgg<L> {
        let slice = &self.values[l..r];
        slice[1..]
            .iter()
            .fold(slice[0].clone(), |a, b| L::agg_operate(&a, b))
    }

    fn agg(&self, edge: u32) -> MapAgg<L> {
        let mut agg = self.nodes[(edge >> 1) as usize].agg.clone();
        if edge & 1 != 0 {
            L::toggle(&mut agg);
        }
        agg
    }

    fn set(&mut self, u: usize, value: &L::Key) {
        let i = self.pos[u] as usize;
        self.values[i] = L::single_agg(value);
        let mut id = self.leaf[i] as usize;
        let [l, r] = self.nodes[id].children;
        self.nodes[id].agg = self.segment(l as usize, r as usize);
        loop {
            id = (self.nodes[id].link >> 2) as usize;
            if id == 0 {
                break;
            }
            let [left, right] = self.nodes[id].children;
            self.nodes[id].agg = L::agg_operate(&self.agg(left), &self.agg(right));
        }
    }

    #[inline]
    fn boundary(&mut self, i: usize, j: usize, record: bool) -> [u32; 2] {
        let mut a = self.nodes[self.leaf[i] as usize].link;
        let mut b = self.nodes[self.leaf[j] as usize].link;
        while a >> 2 != b >> 2 {
            let left = &self.nodes[(a >> 2) as usize];
            let right = &self.nodes[(b >> 2) as usize];
            if left.height < right.height {
                if record {
                    self.steps[0].push(a);
                }
                a = left.link;
            } else {
                if record {
                    self.steps[1].push(b);
                }
                b = right.link;
            }
        }
        [a, b]
    }

    fn relink(&mut self, u: usize, v: usize, w: usize, x: usize) {
        // The lowest common ancestor of adjacent leaves separates the two
        // pieces. Reuse that branch for the replacement edge.
        let i = self.pos[u] as usize;
        let j = self.pos[v] as usize;
        let leaf = self.leaf[i];
        let (gap, mut pieces, mut link, side) = if leaf == self.leaf[j] {
            let [l, r] = self.nodes[leaf as usize].children;
            let link = self.nodes[leaf as usize].link;
            let y = self.alloc();
            let m = i.max(j);
            let a = self.block(leaf, l as usize, m);
            let b = self.block(y, m, r as usize);
            (self.alloc(), [a, b], link, u32::from(i > j))
        } else {
            let [a, _] = self.boundary(i, j, false);
            let node = &self.nodes[(a >> 2) as usize];
            (a >> 2, node.children, node.link, a >> 1 & 1)
        };
        let mut flip = 0;
        while link != 0 {
            let id = link >> 2;
            flip ^= link & 1;
            let other = (link >> 1 & 1) ^ 1;
            let side = (other ^ flip) as usize;
            let sibling = self.nodes[id as usize].children[other as usize];
            let piece = pieces[side] ^ flip;
            link = self.nodes[id as usize].link;
            pieces[side] = if other == 0 {
                self.join(id, sibling, piece)
            } else {
                self.join(id, piece, sibling)
            } ^ flip;
        }
        let left = (side ^ flip) as usize;
        let mut parts = [
            pieces[flip as usize] ^ flip,
            pieces[(flip ^ 1) as usize] ^ flip,
        ];
        for (side, part) in parts.iter_mut().enumerate() {
            if self.ends[side] == w || self.ends[side] == x {
                *part ^= 1;
                self.ends[side] = [u, v][left ^ side];
            }
        }
        let root = self.join(gap, parts[0], parts[1]);
        self.nodes[(root >> 1) as usize].link = 0;
    }

    fn fold(&mut self, u: usize, v: usize) -> MapAgg<L> {
        let idx = [self.pos[u] as usize, self.pos[v] as usize];
        let [i, j] = idx;
        if self.leaf[i] == self.leaf[j] {
            let mut agg = self.segment(i.min(j), i.max(j) + 1);
            if i > j {
                L::toggle(&mut agg);
            }
            return agg;
        }
        let links = self.boundary(i, j, true);
        let mut halves = [L::agg_unit(), L::agg_unit()];
        for (side, link) in links.into_iter().enumerate() {
            // Only siblings facing the gap belong to the requested path.
            let mut dir = (link >> 1 ^ link) & 1;
            while let Some(step) = self.steps[side].pop() {
                if step >> 1 & 1 == dir {
                    let sibling = self.nodes[(step >> 2) as usize].children[(1 - dir) as usize];
                    halves[side] = L::agg_operate(&self.agg(sibling ^ dir), &halves[side]);
                }
                dir ^= step & 1;
            }
            let pos = idx[side];
            let [l, r] = self.nodes[self.leaf[pos] as usize].children;
            let part = if dir == 0 {
                self.segment(pos, r as usize)
            } else {
                let mut part = self.segment(l as usize, pos + 1);
                L::toggle(&mut part);
                part
            };
            halves[side] = L::agg_operate(&part, &halves[side]);
        }
        let [left, mut right] = halves;
        L::toggle(&mut right);
        L::agg_operate(&left, &right)
    }
}

impl<L> AvlRope for Path<L>
where
    L: ReversibleMapMonoid,
{
    const BALANCE: u32 = 5;

    fn height(&self, edge: u32) -> u32 {
        self.nodes[(edge >> 1) as usize].height
    }

    fn children(&mut self, edge: u32) -> [u32; 2] {
        let [left, right] = self.nodes[(edge >> 1) as usize].children;
        if edge & 1 == 0 {
            [left, right]
        } else {
            [right ^ 1, left ^ 1]
        }
    }

    fn branch(&mut self, id: u32, left: u32, right: u32) -> u32 {
        let height = self.height(left).max(self.height(right)) + 1;
        self.nodes[id as usize] = Node {
            link: 0,
            height,
            children: [left, right],
            agg: L::agg_operate(&self.agg(left), &self.agg(right)),
        };
        self.nodes[(left >> 1) as usize].link = id * 4 + (left & 1);
        self.nodes[(right >> 1) as usize].link = id * 4 + 2 + (right & 1);
        id * 2
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        algebra::{BidirectionalMap, ConcatenateOperation},
        tools::{Xorshift, testutil::ConcatUpdate},
    };

    #[test]
    fn offline_dynamic_tree_path_fold() {
        let mut rng = Xorshift::default();
        for n in (2..=17).chain([31, 32, 33, 127, 128, 129, 511, 512, 513]) {
            let mut order: Vec<_> = (0..n).collect();
            let mut values: Vec<_> = (0..n as i64 + 3).collect();
            let mut edges: Vec<_> = (1..n).map(|v| (v - 1, v)).collect();
            edges.extend([(0, n), (n, n + 1), (n, n + 2)]);
            let mut tree = OfflineDynamicTreePathFold::<ConcatUpdate>::from_edges(
                values.iter().copied(),
                edges,
            );
            tree.relink(1, 0, 0, 1);
            tree.relink(n - 1, n - 2, n - 1, n - 2);
            tree.push_fold_path(0, n - 1);
            tree.push_fold_path(n + 2, n + 1);
            let mut expected = vec![
                values[..n].to_vec(),
                vec![values[n + 2], values[n], values[n + 1]],
            ];
            for step in 0..(20 * n).min(4096) {
                let i = rng.random(1..n);
                let (u, v) = (order[i - 1], order[i]);
                if step & 1 != 0 {
                    order[..i].reverse();
                }
                if step & 2 != 0 {
                    order[i..].reverse();
                }
                let (w, x) = (order[i - 1], order[i]);
                if step & 4 != 0 {
                    tree.relink(v, u, w, x);
                } else {
                    tree.relink(u, v, x, w);
                }
                let p = if step == 0 {
                    n + 2
                } else {
                    rng.random(0..values.len())
                };
                values[p] = rng.random(-100..=100);
                tree.set(p, values[p]);

                let start = rng.random(0..n);
                let end = rng.random(start..n);
                tree.push_fold_path(order[start], order[end]);
                let mut path: Vec<_> = order[start..=end].iter().map(|&v| values[v]).collect();
                expected.push(path.clone());
                path.reverse();
                tree.push_fold_path(order[end], order[start]);
                expected.push(path);

                let root = order.iter().position(|&v| v == 0).unwrap();
                let leaf = n + 2 - step % 2;
                tree.push_fold_path(leaf, order[n - 1]);
                let mut path = vec![values[leaf], values[n]];
                path.extend(order[root..].iter().map(|&v| values[v]));
                expected.push(path);
            }
            assert!(tree.path_core().is_some());
            assert_eq!(tree.solve(), expected);
        }
    }

    #[test]
    fn branching_after_relink() {
        let mut tree =
            OfflineDynamicTreePathFold::<BidirectionalMap<ConcatenateOperation<i32>>>::from_edges(
                (0..5).map(|x| vec![x]),
                [(0, 1), (1, 2), (2, 3), (3, 4)],
            );
        tree.relink(0, 1, 0, 2);
        tree.set(2, vec![-1]);
        tree.push_fold_path(0, 1);
        tree.relink(4, 3, 4, 0);
        tree.push_fold_path(3, 4);
        assert!(tree.path_core().is_none());
        assert_eq!(
            tree.solve(),
            [
                (vec![0, -1, 1], vec![1, -1, 0]),
                (vec![3, -1, 0, 4], vec![4, 0, -1, 3]),
            ]
        );
    }

    #[test]
    fn fixed_branch_depth() {
        for n in [15usize, 16, 17, 31, 32, 33, 127, 128, 129] {
            let new_tree = || {
                OfflineDynamicTreePathFold::<ConcatUpdate>::from_edges(
                    0..n as i64,
                    (1..n).map(|v| (v - 1, v)),
                )
            };
            assert!(new_tree().solve().is_empty());
            let limit = n.ilog2() as usize + 1;
            for depth in [0, limit - 1, limit, limit + 1] {
                let end = n - 1 - depth;
                let mut tree = new_tree();
                tree.relink(0, 1, 0, end);
                tree.push_fold_path(n - 1, 0);
                assert_eq!(tree.path_core().is_some(), depth <= limit);
                let path: Vec<_> = (end as i64..n as i64).rev().chain([0]).collect();
                assert_eq!(tree.solve(), [path]);
            }
        }
    }

    #[test]
    fn branching_before_relink() {
        let mut tree =
            OfflineDynamicTreePathFold::<ConcatUpdate>::from_edges(0..4, [(0, 1), (0, 2), (0, 3)]);
        tree.relink(0, 1, 1, 2);
        tree.relink(0, 3, 0, 3);
        tree.push_fold_path(1, 3);
        assert!(tree.path_core().is_none());
        assert_eq!(tree.solve(), [vec![1, 2, 0, 3]]);
    }
}
