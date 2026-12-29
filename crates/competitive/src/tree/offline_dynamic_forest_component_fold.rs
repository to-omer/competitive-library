use super::{
    AbelianGroup, Invertible, LazyMapAct, LazyMapMonoid, MapAgg, UnionFind, prefetch_block,
};
use std::mem::{replace, swap};

/// Records forest operations on vertices numbered in iteration order.
/// Aggregates and actions must be abelian groups, and `act_agg` must always
/// succeed and distribute over aggregation, including inverses.
/// Use `LinkCutTree` when later operations depend on earlier results or the
/// aggregates are not groups.
pub struct OfflineDynamicForestComponentFold<L>
where
    L: LazyMapMonoid,
{
    values: Vec<MapAgg<L>>,
    events: Vec<Event>,
    deltas: Vec<MapAgg<L>>,
    actions: Vec<LazyMapAct<L>>,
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
            deltas: Vec::new(),
            actions: Vec::new(),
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
        self.record(u, v, Kind::Link);
    }

    /// Adds edges in iteration order, preserving the forest.
    pub fn link_edges<E>(&mut self, edges: E)
    where
        E: IntoIterator<Item = (usize, usize)>,
    {
        let edges = edges.into_iter();
        self.events.reserve(edges.size_hint().0);
        for (u, v) in edges {
            self.link(u, v);
        }
    }

    /// Removes an existing undirected edge.
    pub fn cut(&mut self, u: usize, v: usize) {
        self.record(u, v, Kind::Cut);
    }

    /// Adds a group element to the current contribution of one vertex.
    /// For `RangeSumRangeAdd`, pass `(delta, 0)` to leave the count unchanged.
    pub fn add_vertex(&mut self, u: usize, delta: MapAgg<L>) {
        self.record(u, u, Kind::Add);
        self.deltas.push(delta);
    }

    pub fn update_component(&mut self, u: usize, act: LazyMapAct<L>) {
        self.record(u, u, Kind::Update);
        self.actions.push(act);
    }

    pub fn push_fold_component(&mut self, u: usize) {
        self.record(u, u, Kind::Fold);
    }

    /// Updates the subtree of `u` across the edge `(u, parent)`, keeping the edge.
    pub fn update_subtree(&mut self, u: usize, parent: usize, act: LazyMapAct<L>) {
        self.record(u, parent, Kind::UpdateSide);
        self.actions.push(act);
    }

    /// Records a fold over the subtree of `u` across the edge `(u, parent)`.
    pub fn push_fold_subtree(&mut self, u: usize, parent: usize) {
        self.record(u, parent, Kind::FoldSide);
    }

    /// Returns the results of component and subtree folds in registration order.
    pub fn solve(mut self) -> Vec<MapAgg<L>>
    where
        L::AggMonoid: AbelianGroup,
        L::ActMonoid: AbelianGroup,
    {
        let n = self.values.len();
        let q = self.events.len();
        let mut actions = self.actions.into_iter();
        let mut deltas = self.deltas.into_iter();
        let mut answers = Vec::new();
        if self
            .events
            .iter()
            .all(|e| matches!(e.kind, Kind::Update | Kind::Add | Kind::Fold))
        {
            for e in self.events {
                let agg = &mut self.values[e.u as usize];
                match e.kind {
                    Kind::Update => *agg = L::act_agg(agg, &actions.next().unwrap()).unwrap(),
                    Kind::Add => L::agg_operate_assign(agg, &deltas.next().unwrap()),
                    Kind::Fold => answers.push(agg.clone()),
                    _ => unreachable!(),
                }
            }
            return answers;
        }
        let mut head = vec![0; n];
        let mut next = vec![0; q + 1];
        let mut count = 0;
        for (i, &event) in self.events.iter().enumerate() {
            count += matches!(event.kind, Kind::Fold | Kind::FoldSide) as usize;
            if matches!(
                event.kind,
                Kind::Link | Kind::Cut | Kind::FoldSide | Kind::UpdateSide
            ) {
                let (u, v) = (event.u, event.v);
                next[i + 1] = replace(&mut head[u.min(v) as usize], (i + 1) as u32);
            }
        }
        if count == 0 {
            return Vec::new();
        }
        // Match by the larger endpoint within each bucket. A subtree
        // operation ends one lifetime and starts the next at the same time.
        let end_time = u32::try_from(q + 1).unwrap();
        let mut last = vec![end_time; n];
        for (u, &first) in head.iter().enumerate() {
            let mut i = first;
            while i != 0 {
                let event = self.events[i as usize - 1];
                let (a, b) = (event.u, event.v);
                let end = if event.kind == Kind::Link {
                    end_time
                } else {
                    i
                };
                let t = replace(&mut last[(a ^ b) as usize ^ u], end);
                i = replace(&mut next[i as usize], t);
            }
        }

        // Contract permanent initial edges. Build the others in reverse
        // cut order, so each union joins roots and never needs a rotation.
        let mut owner = vec![0; q + 2];
        let mut groups = UnionFind::new(n);
        let mut start = 0;
        for &event in &self.events {
            if event.kind != Kind::Link {
                break;
            }
            let (u, v) = (event.u, event.v);
            start += 1;
            if next[start] as usize > q {
                groups.unite(u as usize, v as usize);
            } else {
                owner[next[start] as usize] = u32::MAX;
            }
        }
        let mut nodes = Vec::with_capacity(n);
        for root in groups.roots() {
            last[root] = nodes.len() as u32;
            nodes.push(Node::<L> {
                parent: u32::MAX,
                size: 0,
                until: 0,
                agg: L::agg_unit(),
                act: L::act_unit(),
            });
        }
        for (u, agg) in self.values.into_iter().enumerate() {
            let id = last[groups.find_root(u)];
            head[u] = id;
            nodes[id as usize].size += 1;
            L::agg_operate_assign(&mut nodes[id as usize].agg, &agg);
        }

        for t in (start + 1..=q).rev() {
            let e = &mut self.events[t - 1];
            e.u = head[e.u as usize];
            e.v = head[e.v as usize];
            if owner[t] != u32::MAX {
                continue;
            }
            let (u, v) = (e.u as usize, e.v as usize);
            let [mut x, mut y] = [u, v].map(|mut x| {
                while nodes[x].parent != u32::MAX {
                    x = nodes[x].parent as usize;
                }
                x
            });
            if nodes[x].size > nodes[y].size {
                swap(&mut x, &mut y);
            }
            nodes[x].parent = y as u32;
            nodes[x].until = t as u32;
            owner[t] = x as u32;
            nodes[y].size += nodes[x].size;
            nodes[y].agg = L::agg_operate(&nodes[y].agg, &nodes[x].agg);
        }
        let mut forest = AntiMonopolyTree::<L> {
            nodes,
            owner,
            remaining: q * n.ilog2() as usize,
        };
        answers.reserve_exact(count);
        for (i, &event) in self.events.iter().enumerate().skip(start) {
            let t = i + 1;
            if let Some(&ahead) = self.events.get(i + 3) {
                prefetch_block(&forest.nodes[ahead.u as usize]);
                prefetch_block(&forest.nodes[ahead.v as usize]);
                prefetch_block(&forest.nodes[forest.owner[t + 3] as usize]);
            }
            let (u, v) = (event.u as usize, event.v as usize);
            if matches!(event.kind, Kind::Cut | Kind::UpdateSide | Kind::FoldSide) {
                forest.cut(t);
                if event.kind == Kind::Cut {
                    continue;
                }
            }
            let (root, mut path) = if event.kind == Kind::Link {
                (u, forest.link_path(u))
            } else {
                forest.balance(u)
            };
            match event.kind {
                Kind::Add => {
                    let mut cursor = forest.cursor(u, path);
                    let inverse = L::ActMonoid::inverse(&cursor.above);
                    cursor.delta = L::act_agg(&deltas.next().unwrap(), &inverse).unwrap();
                    L::agg_operate_assign(&mut forest.nodes[u].agg, &cursor.delta);
                    forest.ascend_to_root(cursor);
                    continue;
                }
                Kind::Update | Kind::UpdateSide => {
                    let act = actions.next().unwrap();
                    forest.nodes[root].apply(&act);
                    if event.kind == Kind::Update {
                        continue;
                    }
                    L::act_operate_assign(&mut path, &act);
                }
                Kind::Fold | Kind::FoldSide => {
                    answers.push(forest.nodes[root].agg.clone());
                    if event.kind == Kind::Fold {
                        continue;
                    }
                }
                _ => {}
            }
            forest.link(forest.cursor(u, path), v, next[t]);
        }
        answers
    }

    fn record(&mut self, u: usize, v: usize, kind: Kind) {
        self.events.push(Event {
            u: u as u32,
            v: v as u32,
            kind,
        });
    }
}

#[derive(Clone, Copy)]
struct Event {
    u: u32,
    v: u32,
    kind: Kind,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Link,
    Cut,
    FoldSide,
    UpdateSide,
    Add,
    Update,
    Fold,
}

// The minimum cut time on every path is preserved even when its edges
// change. Thus the next cut splits the same components in both forests.
struct AntiMonopolyTree<L>
where
    L: LazyMapMonoid,
{
    nodes: Vec<Node<L>>,
    owner: Vec<u32>,
    // Without lazy actions a link can skip both initial root walks.
    // Bound the total unbalanced work, then rebalance every accessed path.
    remaining: usize,
}

struct Node<L>
where
    L: LazyMapMonoid,
{
    parent: u32,
    size: u32,
    until: u32,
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
    size_delta: u32,
    delta: MapAgg<L>,
}

impl<L> AntiMonopolyTree<L>
where
    L: LazyMapMonoid,
    L::AggMonoid: AbelianGroup,
    L::ActMonoid: AbelianGroup,
{
    #[inline]
    fn link_path(&mut self, u: usize) -> LazyMapAct<L> {
        if size_of::<LazyMapAct<L>>() == 0 && self.remaining != 0 {
            L::act_unit()
        } else {
            self.balance(u).1
        }
    }

    fn balance(&mut self, mut u: usize) -> (usize, LazyMapAct<L>) {
        let nodes = &mut self.nodes;
        let mut path = L::act_unit();
        loop {
            let p = nodes[u].parent as usize;
            if p == u32::MAX as usize {
                return (u, L::act_operate(&path, &nodes[u].act));
            }
            if 3 * nodes[u].size as u64 <= 2 * nodes[p].size as u64 {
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
                nodes[p].parent = u as u32;
                let until = nodes[u].until;
                nodes[u].until = nodes[p].until;
                nodes[p].until = until;
                self.owner[until as usize] = p as u32;
                self.owner[nodes[u].until as usize] = u as u32;
            }
        }
    }

    fn cut(&mut self, time: usize) {
        let u = self.owner[time] as usize;
        self.balance(self.nodes[u].parent as usize);
        let nodes = &mut self.nodes;
        let mut p = nodes[u].parent as usize;
        while p != u32::MAX as usize {
            let act = nodes[p].act.clone();
            nodes[u].apply(&act);
            nodes[p].size -= nodes[u].size;
            nodes[p].agg = L::AggMonoid::rinv_operate(&nodes[p].agg, &nodes[u].agg);
            p = nodes[p].parent as usize;
        }
        nodes[u].parent = u32::MAX;
        nodes[u].until = 0;
    }

    fn cursor(&self, u: usize, path: LazyMapAct<L>) -> Cursor<L> {
        Cursor {
            u,
            above: L::ActMonoid::rinv_operate(&path, &self.nodes[u].act),
            size_delta: 0,
            delta: L::agg_unit(),
        }
    }

    fn ascend(&mut self, cursor: &mut Cursor<L>, p: usize) {
        if size_of::<LazyMapAct<L>>() == 0 {
            self.remaining = self.remaining.saturating_sub(1);
        }
        let parent = &mut self.nodes[p];
        cursor.u = p;
        cursor.above = L::ActMonoid::rinv_operate(&cursor.above, &parent.act);
        cursor.delta = L::act_agg(&cursor.delta, &parent.act).unwrap();
        parent.size = parent.size.wrapping_add(cursor.size_delta);
        L::agg_operate_assign(&mut parent.agg, &cursor.delta);
    }

    fn ascend_to_root(&mut self, mut cursor: Cursor<L>) {
        while self.nodes[cursor.u].parent != u32::MAX {
            let parent = self.nodes[cursor.u].parent as usize;
            self.ascend(&mut cursor, parent);
        }
    }

    fn link(&mut self, mut left: Cursor<L>, v: usize, mut until: u32) {
        let path = self.link_path(v);
        let mut right = self.cursor(v, path);
        for cursor in [&mut left, &mut right] {
            while self.nodes[cursor.u].until >= until {
                if size_of::<LazyMapAct<L>>() == 0 {
                    self.remaining = self.remaining.saturating_sub(1);
                }
                cursor.u = self.nodes[cursor.u].parent as usize;
                L::ActMonoid::rinv_operate_assign(&mut cursor.above, &self.nodes[cursor.u].act);
            }
        }
        loop {
            if self.nodes[left.u].size > self.nodes[right.u].size {
                swap(&mut left, &mut right);
            }
            let nodes = &mut self.nodes;
            let (x, y) = (left.u, right.u);
            let p = nodes[x].parent as usize;
            left.size_delta = left.size_delta.wrapping_sub(nodes[x].size);
            L::AggMonoid::rinv_operate_assign(&mut left.delta, &nodes[x].agg);

            // Move x into y's coordinate system without pushing either
            // component's past updates onto newly attached vertices.
            let delta = L::ActMonoid::rinv_operate(&left.above, &right.above);
            let value = L::act_agg(&nodes[x].agg, &delta).unwrap();
            let relative = L::ActMonoid::rinv_operate(&delta, &nodes[y].act);
            nodes[x].apply(&relative);
            nodes[x].parent = y as u32;
            self.owner[until as usize] = x as u32;
            swap(&mut until, &mut nodes[x].until);
            nodes[y].size += nodes[x].size;
            L::agg_operate_assign(&mut nodes[y].agg, &value);
            right.size_delta = right.size_delta.wrapping_add(nodes[x].size);
            L::agg_operate_assign(&mut right.delta, &value);
            if p == u32::MAX as usize {
                self.ascend_to_root(right);
                return;
            }
            self.ascend(&mut left, p);
            // Edges lasting at least as long as the new edge can be
            // traversed without changing any path minimum.
            for cursor in [&mut left, &mut right] {
                while self.nodes[cursor.u].until >= until {
                    self.ascend(cursor, self.nodes[cursor.u].parent as usize);
                }
            }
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
        tree::{MixedTree, PathTree, PruferSequence, StarTree},
    };

    fn component(adj: &[Vec<usize>], u: usize) -> Vec<usize> {
        fn visit(adj: &[Vec<usize>], u: usize, p: usize, vertices: &mut Vec<usize>) {
            vertices.push(u);
            for &v in &adj[u] {
                if v != p {
                    visit(adj, v, u, vertices);
                }
            }
        }
        let mut vertices = Vec::new();
        visit(adj, u, u, &mut vertices);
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
                    let mut vertices = component(&adj, u);
                    if !vertices.contains(&v) {
                        vertices.extend(component(&adj, v));
                        a.link(u, v);
                        b.link(u, v);
                        adj[u].push(v);
                        adj[v].push(u);
                        edges.push((u, v));
                    } else if !edges.is_empty() {
                        let (x, y) = edges.swap_remove(rng.random(0..edges.len()));
                        a.cut(y, x);
                        b.cut(y, x);
                        adj[x].retain(|&w| w != y);
                        adj[y].retain(|&w| w != x);
                        vertices = component(&adj, u);
                    }
                    let delta = rng.random(-100..=100);
                    a.add_vertex(u, delta);
                    point[u] += delta;
                    b.update_component(u, delta);
                    for &w in &vertices {
                        all[w] += delta;
                    }
                    let change = rng.random(-100..=100);
                    b.add_vertex(v, (change, 0));
                    all[v] += change;
                    if !vertices.contains(&v) {
                        vertices = component(&adj, v);
                    }
                    a.push_fold_component(v);
                    b.push_fold_component(v);
                    let mut sum = 0;
                    let mut total = 0;
                    for &w in &vertices {
                        sum += point[w];
                        total += all[w];
                    }
                    point_sums.push(sum);
                    component_sums.push((total, vertices.len() as i64));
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

    #[test]
    fn subtree_and_component_folds() {
        let mut rng = Xorshift::default();
        for n in (2..=12).chain([31, 32, 33, 127, 256, 511]) {
            for graph in [
                rng.random(PathTree(n)),
                rng.random(StarTree(n)),
                rng.random(PruferSequence(n)),
            ] {
                let mut adj: Vec<Vec<_>> = graph
                    .vertices()
                    .map(|u| graph.neighbors(u).map(|a| a.to).collect())
                    .collect();
                let mut values: Vec<i64> = rng.random_iter(-100..=100).take(n).collect();
                let mut counts = vec![1i64; n];
                let mut tree =
                    OfflineDynamicForestComponentFold::<RangeSumRangeAdd<i64>>::from_edges(
                        values.iter().copied(),
                        graph.edges.iter().copied(),
                    );
                let mut expected = Vec::new();
                let mut edges = graph.edges;
                for i in 0..n * 8 {
                    let edge = &mut edges[rng.random(0..n - 1)];
                    let (u, v) = *edge;
                    let (u, v) = if i % 2 == 0 { (u, v) } else { (v, u) };
                    let change = rng.random(-100..=100);
                    tree.update_component(v, change);
                    for (value, &count) in values.iter_mut().zip(&counts) {
                        *value += change * count;
                    }
                    adj[u].retain(|&x| x != v);
                    let side = component(&adj, u);
                    let delta = rng.random(-100..=100);
                    tree.update_subtree(u, v, delta);
                    for &x in &side {
                        values[x] += delta * counts[x];
                    }
                    let total = values.iter().sum::<i64>();
                    let count = counts.iter().sum::<i64>();
                    tree.push_fold_component(v);
                    expected.push((total, count));

                    let add = rng.random(-100..=100);
                    tree.add_vertex(u, (add, 1));
                    values[u] += add;
                    counts[u] += 1;
                    let sum = side.iter().map(|&x| values[x]).sum::<i64>();
                    let len = side.iter().map(|&x| counts[x]).sum::<i64>();
                    tree.push_fold_subtree(u, v);
                    tree.push_fold_subtree(v, u);
                    expected.push((sum, len));
                    expected.push((total + add - sum, count + 1 - len));
                    if i % 3 == 0 {
                        let w = side[rng.random(0..side.len())];
                        tree.cut(u, v);
                        tree.link(w, v);
                        adj[v].retain(|&x| x != u);
                        adj[v].push(w);
                        adj[w].push(v);
                        *edge = (w, v);
                    } else {
                        adj[u].push(v);
                    }
                }
                assert_eq!(tree.solve(), expected);
            }
        }
    }

    #[test]
    fn relink_after_vertex_additions() {
        // The first link ascends once and each addition twice, against a budget of 6 + additions.
        for additions in 4..=8 {
            let mut forest = OfflineDynamicForestComponentFold::<
                EmptyActLazy<AdditiveOperation<i64>>,
            >::from_edges([1, 2, 3], [(0, 1)]);
            forest.push_fold_component(0);
            forest.link(2, 0);
            for _ in 0..additions {
                forest.add_vertex(2, 1);
            }
            forest.cut(0, 1);
            forest.link(2, 1);
            forest.push_fold_component(1);
            assert_eq!(forest.solve(), [3, 6 + additions]);
        }
    }

    #[test]
    fn fixed_components() {
        for n in 2..=16 {
            for (m, q) in [(0, n), (n / 2, n), (n - 1, n), (n - 1, 0)] {
                let mut values: Vec<_> = (1..=n as i64).collect();
                let mut forest =
                    OfflineDynamicForestComponentFold::<RangeSumRangeAdd<i64>>::from_edges(
                        values.iter().copied(),
                        (1..=m).map(|v| (v - 1, v)),
                    );
                forest.update_component(0, 1);
                for value in &mut values[..=m] {
                    *value += 1;
                }
                forest.add_vertex(n - 1, (1, 0));
                values[n - 1] += 1;
                let mut expected = Vec::new();
                for u in 0..q {
                    forest.push_fold_component(u);
                    let group = if u <= m {
                        &values[..=m]
                    } else {
                        &values[u..=u]
                    };
                    expected.push((group.iter().sum::<i64>(), group.len() as i64));
                }
                assert_eq!(forest.solve(), expected);
            }
        }
    }
}
