use super::{AbelianGroup, Invertible, LazyMapAct, LazyMapMonoid, MapAgg};
use std::mem::{replace, swap};

/// Records forest operations on vertices numbered in iteration order.
/// Aggregates and actions must be abelian groups, and `act_agg` must always
/// succeed and distribute over aggregation, including inverses.
pub struct OfflineDynamicForestComponentFold<L>
where
    L: LazyMapMonoid,
{
    values: Vec<MapAgg<L>>,
    events: Vec<Event<L>>,
}

impl<L> FromIterator<L::Key> for OfflineDynamicForestComponentFold<L>
where
    L: LazyMapMonoid,
{
    fn from_iter<I>(iter: I) -> Self
    where
        I: IntoIterator<Item = L::Key>,
    {
        Self {
            values: iter.into_iter().map(|v| L::single_agg(&v)).collect(),
            events: Vec::new(),
        }
    }
}

impl<L> OfflineDynamicForestComponentFold<L>
where
    L: LazyMapMonoid,
{
    /// The edges must form a forest over the vertices in iteration order.
    pub fn from_edges<T, E>(values: T, edges: E) -> Self
    where
        T: IntoIterator<Item = L::Key>,
        E: IntoIterator<Item = (usize, usize)>,
    {
        let mut forest: Self = values.into_iter().collect();
        forest.link_edges(edges);
        forest
    }

    /// The endpoints must be in different components.
    pub fn link(&mut self, u: usize, v: usize) {
        self.events.push(Event::Link(u, v));
    }

    /// Adds edges in iteration order, preserving the forest.
    pub fn link_edges<E>(&mut self, edges: E)
    where
        E: IntoIterator<Item = (usize, usize)>,
    {
        for (u, v) in edges {
            self.link(u, v);
        }
    }

    /// Removes an existing undirected edge.
    pub fn cut(&mut self, u: usize, v: usize) {
        self.events.push(Event::Cut(u, v));
    }

    /// Adds a group element to the current contribution of one vertex.
    /// For `RangeSumRangeAdd`, pass `(delta, 0)` to leave the count unchanged.
    pub fn add_vertex(&mut self, u: usize, delta: MapAgg<L>) {
        self.events.push(Event::Add(u, delta));
    }

    pub fn update_component(&mut self, u: usize, act: LazyMapAct<L>) {
        self.events.push(Event::Update(u, act));
    }

    pub fn push_fold_component(&mut self, u: usize) {
        self.events.push(Event::Fold(u));
    }

    /// Returns the results of `push_fold_component` in registration order.
    pub fn solve(self) -> Vec<MapAgg<L>>
    where
        L::AggMonoid: AbelianGroup,
        L::ActMonoid: AbelianGroup,
    {
        let n = self.values.len();
        let q = self.events.len();
        // Bucket by the smaller endpoint in reverse time. Within each bucket
        // the larger endpoint identifies the next cut of the same edge.
        let mut next = vec![q; q];
        let mut head = vec![q; n];
        for (t, event) in self.events.iter().enumerate() {
            if let &Event::Link(u, v) | &Event::Cut(u, v) = event {
                next[t] = replace(&mut head[u.min(v)], t);
            }
        }
        let mut last = vec![q; n];
        for mut i in head {
            while i < q {
                let j = next[i];
                match self.events[i] {
                    Event::Link(u, v) => next[i] = replace(&mut last[u.max(v)], q),
                    Event::Cut(u, v) => last[u.max(v)] = i,
                    _ => unreachable!(),
                }
                i = j;
            }
        }

        let mut forest = AntiMonopolyTree::<L> {
            nodes: self
                .values
                .into_iter()
                .map(|agg| Node {
                    parent: n,
                    size: 1,
                    until: 0,
                    agg,
                    act: L::act_unit(),
                })
                .collect(),
            owner: vec![n; q + 1],
        };
        let mut answers = Vec::new();
        for (t, event) in self.events.into_iter().enumerate() {
            match event {
                Event::Link(u, v) => forest.link(u, v, next[t]),
                Event::Cut(..) => forest.cut(t),
                Event::Add(u, delta) => {
                    let mut cursor = forest.cursor(u);
                    // The delta is in the component's coordinates, excluding past updates.
                    let inverse = L::ActMonoid::inverse(&cursor.above);
                    cursor.delta = L::act_agg(&delta, &inverse).unwrap();
                    L::agg_operate_assign(&mut forest.nodes[u].agg, &cursor.delta);
                    forest.ascend_to_root(cursor);
                }
                Event::Update(u, act) => {
                    let (root, _) = forest.balance(u);
                    forest.nodes[root].apply(&act);
                }
                Event::Fold(u) => {
                    let (root, _) = forest.balance(u);
                    answers.push(forest.nodes[root].agg.clone());
                }
            }
        }
        answers
    }
}

enum Event<L>
where
    L: LazyMapMonoid,
{
    Link(usize, usize),
    Cut(usize, usize),
    Add(usize, MapAgg<L>),
    Update(usize, LazyMapAct<L>),
    Fold(usize),
}

// The minimum cut time on every path is preserved even when its edges
// change. Thus the next cut splits the same components in both forests.
struct AntiMonopolyTree<L>
where
    L: LazyMapMonoid,
{
    nodes: Vec<Node<L>>,
    owner: Vec<usize>,
}

struct Node<L>
where
    L: LazyMapMonoid,
{
    parent: usize,
    size: usize,
    until: usize,
    agg: MapAgg<L>,
    act: LazyMapAct<L>,
}

impl<L> Node<L>
where
    L: LazyMapMonoid,
{
    fn apply(&mut self, act: &LazyMapAct<L>) {
        self.agg = L::act_agg(&self.agg, act).unwrap();
        L::act_operate_assign(&mut self.act, act);
    }
}

// Changes already included at u but not yet in its ancestors.
struct Cursor<L>
where
    L: LazyMapMonoid,
{
    u: usize,
    above: LazyMapAct<L>,
    size_delta: isize,
    delta: MapAgg<L>,
}

impl<L> AntiMonopolyTree<L>
where
    L: LazyMapMonoid,
    L::AggMonoid: AbelianGroup,
    L::ActMonoid: AbelianGroup,
{
    fn balance(&mut self, mut u: usize) -> (usize, LazyMapAct<L>) {
        let nodes = &mut self.nodes;
        let mut path = L::act_unit();
        loop {
            let p = nodes[u].parent;
            if p == nodes.len() {
                return (u, L::act_operate(&path, &nodes[u].act));
            }
            if 3 * nodes[u].size <= 2 * nodes[p].size {
                L::act_operate_assign(&mut path, &nodes[u].act);
                u = p;
                continue;
            }
            // Skip p if its edge survives longer. Otherwise rotate the
            // earlier cut above p, keeping its time on the separating edge.
            let act = nodes[p].act.clone();
            nodes[u].apply(&act);
            nodes[p].size -= nodes[u].size;
            nodes[p].agg = L::AggMonoid::rinv_operate(&nodes[p].agg, &nodes[u].agg);
            nodes[u].parent = nodes[p].parent;
            if nodes[u].until > nodes[p].until {
                nodes[u].size += nodes[p].size;
                nodes[u].agg = L::agg_operate(&nodes[u].agg, &nodes[p].agg);
                let inverse = L::ActMonoid::inverse(&nodes[u].act);
                nodes[p].apply(&inverse);
                nodes[p].parent = u;
                let until = nodes[u].until;
                nodes[u].until = nodes[p].until;
                nodes[p].until = until;
                self.owner[until] = p;
                self.owner[nodes[u].until] = u;
            }
        }
    }

    fn cut(&mut self, time: usize) {
        self.balance(self.owner[time]);
        let u = self.owner[time];
        let nodes = &mut self.nodes;
        let mut p = nodes[u].parent;
        while p != nodes.len() {
            let act = nodes[p].act.clone();
            nodes[u].apply(&act);
            nodes[p].size -= nodes[u].size;
            nodes[p].agg = L::AggMonoid::rinv_operate(&nodes[p].agg, &nodes[u].agg);
            p = nodes[p].parent;
        }
        nodes[u].parent = nodes.len();
        nodes[u].until = 0;
    }

    fn cursor(&mut self, u: usize) -> Cursor<L> {
        let (_, path) = self.balance(u);
        Cursor {
            u,
            above: L::ActMonoid::rinv_operate(&path, &self.nodes[u].act),
            size_delta: 0,
            delta: L::agg_unit(),
        }
    }

    fn ascend(&mut self, cursor: &mut Cursor<L>, p: usize) {
        let parent = &mut self.nodes[p];
        cursor.u = p;
        cursor.above = L::ActMonoid::rinv_operate(&cursor.above, &parent.act);
        cursor.delta = L::act_agg(&cursor.delta, &parent.act).unwrap();
        parent.size = parent.size.wrapping_add_signed(cursor.size_delta);
        L::agg_operate_assign(&mut parent.agg, &cursor.delta);
    }

    fn ascend_to_root(&mut self, mut cursor: Cursor<L>) {
        while self.nodes[cursor.u].parent != self.nodes.len() {
            let parent = self.nodes[cursor.u].parent;
            self.ascend(&mut cursor, parent);
        }
    }

    fn link(&mut self, u: usize, v: usize, mut until: usize) {
        let mut left = self.cursor(u);
        let mut right = self.cursor(v);
        loop {
            // Edges lasting at least as long as the new edge can be
            // traversed without changing any path minimum.
            for cursor in [&mut left, &mut right] {
                while self.nodes[cursor.u].until >= until {
                    self.ascend(cursor, self.nodes[cursor.u].parent);
                }
            }
            if self.nodes[left.u].size > self.nodes[right.u].size {
                swap(&mut left, &mut right);
            }
            let nodes = &mut self.nodes;
            let (x, y) = (left.u, right.u);
            let p = nodes[x].parent;
            left.size_delta -= nodes[x].size as isize;
            L::AggMonoid::rinv_operate_assign(&mut left.delta, &nodes[x].agg);

            // Move x into y's coordinate system without pushing either
            // component's past updates onto newly attached vertices.
            let delta = L::ActMonoid::rinv_operate(&left.above, &right.above);
            let value = L::act_agg(&nodes[x].agg, &delta).unwrap();
            let relative = L::ActMonoid::rinv_operate(&delta, &nodes[y].act);
            nodes[x].apply(&relative);
            nodes[x].parent = y;
            self.owner[until] = x;
            swap(&mut until, &mut nodes[x].until);
            nodes[y].size += nodes[x].size;
            L::agg_operate_assign(&mut nodes[y].agg, &value);
            right.size_delta += nodes[x].size as isize;
            L::agg_operate_assign(&mut right.delta, &value);
            if p == nodes.len() {
                self.ascend_to_root(right);
                return;
            }
            self.ascend(&mut left, p);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        algebra::{AdditiveOperation, EmptyActLazy, RangeSumRangeAdd},
        graph::Graph,
        tools::Xorshift,
        tree::{MixedTree, PathTree, StarTree},
    };

    fn component(adj: &[Vec<usize>], u: usize) -> Vec<usize> {
        let mut vertices = vec![u];
        let mut stack = vec![(u, u)];
        while let Some((u, p)) = stack.pop() {
            for &v in &adj[u] {
                if v != p {
                    vertices.push(v);
                    stack.push((v, u));
                }
            }
        }
        vertices
    }

    #[test]
    fn offline_dynamic_forest_component_fold() {
        let mut rng = Xorshift::default();
        for n in (0..=16).chain([31, 32, 33, 127, 128, 129, 511, 512, 513]) {
            for graph in [
                rng.random(PathTree(n)),
                rng.random(StarTree(n)),
                rng.random(MixedTree(n)),
            ] {
                let mut adj: Vec<Vec<_>> = graph
                    .vertices()
                    .map(|u| graph.neighbors(u).map(|a| a.to).collect())
                    .collect();
                let mut edges = graph.edges;
                let mut point: Vec<i64> = rng.random_iter(-100..=100).take(n).collect();
                let mut all = point.clone();
                let mut a = OfflineDynamicForestComponentFold::<
                    EmptyActLazy<AdditiveOperation<i64>>,
                >::from_edges(point.iter().copied(), edges.iter().copied());
                let mut b = OfflineDynamicForestComponentFold::<RangeSumRangeAdd<i64>>::from_edges(
                    all.iter().copied(),
                    edges.iter().copied(),
                );
                let mut point_sums = Vec::new();
                let mut component_sums = Vec::new();
                for _ in 0..10 * n {
                    let u = rng.random(0..n);
                    let v = rng.random(0..n);
                    if !component(&adj, u).contains(&v) {
                        a.link(u, v);
                        b.link(u, v);
                        adj[u].push(v);
                        adj[v].push(u);
                        edges.push((u, v));
                    } else if !edges.is_empty() {
                        let (u, v) = edges.swap_remove(rng.random(0..edges.len()));
                        a.cut(v, u);
                        b.cut(v, u);
                        adj[u].retain(|&w| w != v);
                        adj[v].retain(|&w| w != u);
                    }
                    let delta = rng.random(-100..=100);
                    a.add_vertex(u, delta);
                    point[u] += delta;
                    b.update_component(u, delta);
                    for w in component(&adj, u) {
                        all[w] += delta;
                    }
                    let change = rng.random(-100..=100);
                    b.add_vertex(v, (change, 0));
                    all[v] += change;
                    let vertices = component(&adj, v);
                    a.push_fold_component(v);
                    b.push_fold_component(v);
                    point_sums.push(vertices.iter().map(|&w| point[w]).sum::<i64>());
                    component_sums.push((
                        vertices.iter().map(|&w| all[w]).sum(),
                        vertices.len() as i64,
                    ));
                }
                assert_eq!(a.solve(), point_sums);
                assert_eq!(b.solve(), component_sums);
            }
        }
    }

    #[test]
    fn vertex_contributions_after_component_updates() {
        let mut forest = OfflineDynamicForestComponentFold::<RangeSumRangeAdd<i64>>::from_edges(
            [1, 2],
            [(0, 1)],
        );
        forest.update_component(0, 10);
        forest.add_vertex(0, (7, 1));
        forest.add_vertex(1, (5, 1));
        forest.push_fold_component(0);
        forest.update_component(1, -2);
        forest.cut(0, 1);
        forest.push_fold_component(0);
        forest.push_fold_component(1);
        assert_eq!(forest.solve(), [(35, 4), (14, 2), (13, 2)]);
    }
}
