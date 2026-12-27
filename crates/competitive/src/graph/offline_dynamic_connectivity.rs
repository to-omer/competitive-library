use super::{
    AbelianGroup, Group, UnionFindBase,
    union_find::{FnMerger, UfMergeSpec, Undoable, UnionBySize},
};
use std::mem::replace;

/// Records operations on an undirected multigraph with vertices numbered in
/// iteration order. Use `solve_with_merger` for static vertex data
/// without an inverse and `add_vertex` for abelian group updates.
/// For forests with component folds alone, `OfflineDynamicForestComponentFold`
/// is faster and also supports updating a whole component.
pub struct OfflineDynamicConnectivity<G = (), P = (), Q = usize>
where
    G: AbelianGroup,
    P: Group,
{
    values: Vec<G::T>,
    edges: Vec<Event<P::T>>,
    updates: Vec<(usize, usize, G::T)>,
    queries: Vec<(usize, Q)>,
}

/// Components at the time of an offline query.
pub struct DynamicComponents<G, P = (), M = ()>
where
    M: UfMergeSpec<Data: Clone>,
    G: AbelianGroup,
    P: Group,
{
    uf: UnionFindBase<UnionBySize, (), M, P, Undoable>,
    values: Vec<G::T>,
    consistent: bool,
}

impl<G, P, Q> FromIterator<G::T> for OfflineDynamicConnectivity<G, P, Q>
where
    G: AbelianGroup,
    P: Group,
{
    fn from_iter<I>(iter: I) -> Self
    where
        I: IntoIterator<Item = G::T>,
    {
        Self {
            values: iter.into_iter().collect(),
            edges: Vec::new(),
            updates: Vec::new(),
            queries: Vec::new(),
        }
    }
}

impl<P, Q> OfflineDynamicConnectivity<(), P, Q>
where
    P: Group,
{
    pub fn new(n: usize) -> Self {
        std::iter::repeat_n((), n).collect()
    }

    /// Folds static vertex data over each component. `merge(a, b)` folds `b` into `a`
    /// in an unspecified order, after both are cloned to be restored on undo.
    pub fn solve_with_merger<T, F>(
        self,
        init: impl FnMut(usize) -> T,
        merge: F,
        visit: impl FnMut(&mut DynamicComponents<(), P, FnMerger<T, F>>, &Q),
    ) where
        T: Clone,
        F: FnMut(&mut T, &mut T),
        P::T: PartialEq,
    {
        self.run(|n| UnionFindBase::new_with_merger(n, init, merge), visit);
    }
}

impl<G, P, Q> OfflineDynamicConnectivity<G, P, Q>
where
    G: AbelianGroup,
    P: Group,
{
    pub fn from_edges<T, E>(values: T, edges: E) -> Self
    where
        T: IntoIterator<Item = G::T>,
        E: IntoIterator<Item = (usize, usize)>,
    {
        let mut graph: Self = values.into_iter().collect();
        graph.link_edges(edges);
        graph
    }

    /// Adds an edge with identity potential difference.
    pub fn link(&mut self, u: usize, v: usize) {
        self.link_with(u, v, P::unit());
    }

    /// Adds an edge that requires `difference(u, v)` to be `delta`.
    /// Differences compose from left to right along a path.
    pub fn link_with(&mut self, u: usize, v: usize, delta: P::T) {
        self.edges.push(Event {
            u: u.min(v) as u32,
            v: u.max(v) as u32,
            mate: u32::MAX,
            delta: if u > v { P::inverse(&delta) } else { delta },
        });
    }

    pub fn link_edges<E>(&mut self, edges: E)
    where
        E: IntoIterator<Item = (usize, usize)>,
    {
        for (u, v) in edges {
            self.link(u, v);
        }
    }

    /// Removes the most recently added remaining edge between u and v.
    pub fn cut(&mut self, u: usize, v: usize) {
        self.edges.push(Event {
            u: u.min(v) as u32,
            v: u.max(v) as u32,
            mate: 0,
            delta: P::unit(),
        });
    }

    /// Adds a group element to the current value of one vertex.
    pub fn add_vertex(&mut self, u: usize, delta: G::T) {
        self.updates.push((self.queries.len(), u, delta));
    }

    pub fn push_query(&mut self, query: Q) {
        self.queries.push((self.edges.len(), query));
    }

    /// Visits the queries in registration order with the components at each query.
    pub fn solve_with(self, visit: impl FnMut(&mut DynamicComponents<G, P>, &Q))
    where
        P::T: PartialEq,
    {
        self.run(UnionFindBase::new, visit);
    }
}

impl<G, P> OfflineDynamicConnectivity<G, P>
where
    G: AbelianGroup,
    P: Group,
{
    pub fn push_fold_component(&mut self, u: usize) {
        self.push_query(u);
    }

    /// Returns the results of `push_fold_component` in registration order.
    pub fn solve(self) -> Vec<G::T>
    where
        P::T: PartialEq,
    {
        let mut result = Vec::with_capacity(self.queries.len());
        self.solve_with(|state, &u| result.push(state.fold_component(u).clone()));
        result
    }
}

impl<G, P, M> DynamicComponents<G, P, M>
where
    M: UfMergeSpec<Data: Clone>,
    G: AbelianGroup,
    P: Group,
{
    pub fn same(&mut self, u: usize, v: usize) -> bool {
        self.uf.same(u, v)
    }

    pub fn find_root(&mut self, u: usize) -> usize {
        self.uf.find_root(u)
    }

    pub fn size(&mut self, u: usize) -> usize {
        self.uf.size(u)
    }

    pub fn component_count(&self) -> usize {
        self.values.len() - self.uf.history_len()
    }

    pub fn fold_component(&mut self, u: usize) -> &G::T {
        &self.values[self.uf.find_root(u)]
    }

    pub fn merge_data(&mut self, u: usize) -> &M::Data {
        self.uf.merge_data(u)
    }

    /// Returns the potential from u to v, or None if disconnected.
    /// In an inconsistent component the result depends on the spanning tree.
    pub fn difference(&mut self, u: usize, v: usize) -> Option<P::T> {
        self.uf.difference(u, v)
    }

    /// Whether the potential constraints on all current edges are consistent.
    pub fn is_consistent(&self) -> bool {
        self.consistent
    }
}

impl<G, P, M> DynamicComponents<G, P, M>
where
    M: UfMergeSpec<Data: Clone>,
    G: AbelianGroup,
    P: Group<T: PartialEq>,
{
    fn join(&mut self, e: &Event<P::T>) {
        let (mut u, mut v) = (e.u as usize, e.v as usize);
        if size_of::<P::T>() == 0 {
            // Start both searches in parallel when there is no potential to accumulate.
            let steps = if size_of::<G::T>() == 0 { 2 } else { 3 };
            for _ in 0..steps {
                u = self.uf.parent(u).unwrap_or(u);
                v = self.uf.parent(v).unwrap_or(v);
            }
            if u == v {
                return;
            }
        }
        if self.uf.unite_with(u, v, e.delta.clone()) {
            if size_of::<G::T>() == 0 {
                return;
            }
            let (u, v) = self.uf.last_union().unwrap();
            self.values[u] = G::operate(&self.values[u], &self.values[v]);
        } else if size_of::<P::T>() != 0
            && self.consistent
            && self.uf.difference(u, v).unwrap() != e.delta
        {
            self.consistent = false;
        }
    }

    fn snapshot(&self) -> (usize, bool) {
        (self.uf.history_len(), self.consistent)
    }

    fn rollback(&mut self, saved: (usize, bool)) {
        for _ in saved.0..self.uf.history_len() {
            if size_of::<G::T>() != 0 {
                let (u, v) = self.uf.last_union().unwrap();
                // Subtract the current child value so vertex updates survive the split.
                self.values[u] = G::rinv_operate(&self.values[u], &self.values[v]);
            }
            self.uf.undo();
        }
        self.consistent = saved.1;
    }

    fn traverse<Q>(
        &mut self,
        edges: &[Event<P::T>],
        queries: &[(usize, Q)],
        visit: &mut impl FnMut(&mut Self, &Q),
    ) {
        let l = queries[0].0;
        let r = queries.last().unwrap().0;
        if l == r {
            for (_, query) in queries {
                visit(self, query);
            }
            return;
        }
        if edges[l..r].iter().all(|e| e.mate as usize >= r) {
            let mut pos = l;
            for (t, query) in queries {
                for edge in &edges[pos..*t] {
                    self.join(edge);
                }
                pos = *t;
                visit(self, query);
            }
            return;
        }
        if queries.len() > 2 && edges[l..r].iter().all(|e| (e.mate as usize) < l) {
            // Reconstruct the cuts backwards, then visit forwards so vertex
            // updates are never applied before their time.
            let mut pos = r;
            let mut snapshots = Vec::with_capacity(queries.len());
            for (t, _) in queries.iter().rev() {
                for edge in &edges[*t..pos] {
                    self.join(edge);
                }
                pos = *t;
                snapshots.push(self.snapshot());
            }
            for ((_, query), saved) in queries.iter().zip(snapshots.into_iter().rev()) {
                self.rollback(saved);
                visit(self, query);
            }
            return;
        }
        // The current unions cover exactly the edges alive throughout [l, r].
        let (left, right) = queries.split_at(queries.len() / 2);
        let saved = self.snapshot();
        for edge in &edges[left.last().unwrap().0..r] {
            if (edge.mate as usize) < l {
                self.join(edge);
            }
        }
        self.traverse(edges, left, visit);
        self.rollback(saved);
        for edge in &edges[l..right[0].0] {
            if edge.mate as usize >= r {
                self.join(edge);
            }
        }
        // The caller restores its own snapshot after finishing the left child.
        self.traverse(edges, right, visit);
    }
}

impl<G, P, Q> OfflineDynamicConnectivity<G, P, Q>
where
    G: AbelianGroup,
    P: Group,
{
    fn run<M>(
        mut self,
        init: impl FnOnce(usize) -> UnionFindBase<UnionBySize, (), M, P, Undoable>,
        mut visit: impl FnMut(&mut DynamicComponents<G, P, M>, &Q),
    ) where
        M: UfMergeSpec<Data: Clone>,
        P::T: PartialEq,
    {
        let Some(&(first, _)) = self.queries.first() else {
            return;
        };
        let uf = init(self.values.len());
        if self.edges.iter().any(|e| e.mate == 0) {
            pair_edges(self.values.len(), &mut self.edges);
        }
        let mut state = DynamicComponents {
            uf,
            values: self.values,
            consistent: true,
        };
        let last = self.queries.last().unwrap().0;
        for edge in &self.edges[..first] {
            if edge.mate as usize >= last {
                state.join(edge);
            }
        }
        let mut updates = self.updates.into_iter().peekable();
        let mut time = 0;
        state.traverse(&self.edges, &self.queries, &mut |state, query| {
            while let Some((_, mut u, delta)) = updates.next_if(|&(t, ..)| t == time) {
                loop {
                    G::operate_assign(&mut state.values[u], &delta);
                    let Some(p) = state.uf.parent(u) else { break };
                    u = p;
                }
            }
            visit(state, query);
            time += 1;
        });
    }
}

// Before pairing, `mate` is u32::MAX for a link and 0 for a cut. Pairing sets it to the
// index of the matching event.
struct Event<T> {
    delta: T,
    u: u32,
    v: u32,
    mate: u32,
}

fn pair_edges<T>(n: usize, edges: &mut [Event<T>])
where
    T: Clone,
{
    // Group by the smaller endpoint. Within a group, each larger endpoint
    // has a stack of unmatched cuts, empty again at the start of the timeline.
    let mut head = vec![u32::MAX; n];
    let mut next = Vec::with_capacity(edges.len());
    for (i, edge) in edges.iter().enumerate() {
        next.push(replace(&mut head[edge.u as usize], i as u32));
    }
    let mut cuts = vec![u32::MAX; n];
    for mut i in head {
        while i != u32::MAX {
            let edge = &mut edges[i as usize];
            let top = &mut cuts[edge.v as usize];
            if edge.mate == 0 {
                edge.mate = replace(top, i);
            } else if *top != u32::MAX {
                edge.mate = *top;
                edges[*top as usize].delta = edge.delta.clone();
                *top = replace(&mut edges[*top as usize].mate, i);
            }
            i = next[i as usize];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        algebra::{AdditiveOperation, BitXorOperation, Invertible, LinearOperation, Magma},
        num::mint_basic::MInt998244353 as Mint,
        tools::Xorshift,
    };

    #[test]
    fn dynamic_components() {
        OfflineDynamicConnectivity::<()>::new(0).solve_with(|_, _| unreachable!());
        let mut rng = Xorshift::default();
        for (n, steps) in (1..=64).flat_map(|n| [(n, n), (n, 128 * n)]) {
            let mut values: Vec<i64> = rng.random_iter(-100..=100).take(n).collect();
            let mut edges: Vec<_> = (0..n).map(|v| (0, v)).collect();
            let mut graph = OfflineDynamicConnectivity::<AdditiveOperation<i64>, (), _>::from_edges(
                values.iter().copied(),
                edges.iter().copied(),
            );
            let mut queries = 0;
            for t in 0..steps {
                let (u, v) = rng.random((0..n, 0..n));
                if t <= 2 * n || rng.gen_bool(0.75) {
                    let mut labels: Vec<_> = (0..n).collect();
                    let mut count = n;
                    for &(a, b) in &edges {
                        let (x, y) = (labels[a], labels[b]);
                        if x != y {
                            count -= 1;
                            for id in &mut labels {
                                if *id == x {
                                    *id = y;
                                }
                            }
                        }
                    }
                    let members = (0..n).filter(|&i| labels[i] == labels[u]);
                    let size = members.clone().count();
                    let sum = members.map(|i| values[i]).sum::<i64>();
                    graph.push_query((queries, u, v, labels[u] == labels[v], size, count, sum));
                    queries += 1;
                }
                let delta = rng.random(-100..=100);
                values[u] += delta;
                graph.add_vertex(u, delta);
                if t < n || t >= 124 * n || t > 2 * n && rng.gen_bool(0.5) {
                    if !edges.is_empty() {
                        let i = rng.random(0..edges.len());
                        let (a, b) = edges.swap_remove(i);
                        graph.cut(b, a);
                    }
                } else {
                    graph.link(u, v);
                    edges.push((u, v));
                }
            }
            let mut time = 0;
            graph.solve_with(|state, &(t, u, v, same, size, count, sum)| {
                assert_eq!(time, t);
                assert_eq!(state.same(u, v), same);
                assert_eq!(state.size(u), size);
                assert_eq!(state.component_count(), count);
                assert_eq!(*state.fold_component(u), sum);
                time += 1;
            });
            assert_eq!(time, queries);
        }
    }

    #[test]
    fn potential_differences() {
        type P = LinearOperation<Mint>;
        let mut rng = Xorshift::default();
        for n in 1..=84 {
            let weights: Vec<_> = (0..n)
                .map(|i| (Mint::new(i as u32 + 1), Mint::new((i * i) as u32)))
                .collect();
            let mut graph: OfflineDynamicConnectivity<AdditiveOperation<i64>, P, _> =
                (0..n as i64).collect();
            let mut edges = Vec::new();
            for t in 0..128 * n {
                let (u, v) = rng.random((0..n, 0..n));
                if t < n || edges.is_empty() || rng.gen_bool(0.45) {
                    let (x, y) = if t < n { (t, 0) } else { (u, v) };
                    let delta = P::operate(&P::inverse(&weights[x]), &weights[y]);
                    graph.link_with(x, y, delta);
                    edges.push((x, y));
                } else {
                    let (x, y) = edges.swap_remove(rng.random(0..edges.len()));
                    graph.cut(y, x);
                }
                let mut adj = vec![Vec::new(); n];
                for &(x, y) in &edges {
                    adj[x].push(y);
                    adj[y].push(x);
                }
                let mut seen = vec![false; n];
                let mut stack = vec![u];
                seen[u] = true;
                while let Some(x) = stack.pop() {
                    for &y in &adj[x] {
                        if !seen[y] {
                            seen[y] = true;
                            stack.push(y);
                        }
                    }
                }
                let expected = seen[v].then(|| P::operate(&P::inverse(&weights[u]), &weights[v]));
                let sum = (0..n).filter(|&i| seen[i]).sum::<usize>() as i64;
                graph.push_query((u, v, expected, sum));
            }
            graph.solve_with(|state, &(u, v, expected, sum)| {
                assert!(state.is_consistent());
                assert_eq!(state.difference(u, v), expected);
                assert_eq!(*state.fold_component(u), sum);
            });
        }
    }

    #[test]
    fn consistency_and_component_max() {
        let mut rng = Xorshift::default();
        for n in 1..=64 {
            let mut graph = OfflineDynamicConnectivity::<(), BitXorOperation<u8>, _>::new(n);
            let values: Vec<i64> = rng.random_iter(-1000..=1000).take(n).collect();
            let mut edges = Vec::new();
            for t in 0..128 * n {
                let (u, v) = rng.random((0..n, 0..n));
                if t == 0 || edges.is_empty() || t > 1 && rng.gen_bool(0.5) {
                    let (v, delta) = if t == 0 {
                        (u, 1)
                    } else {
                        (v, rng.random(0..=1))
                    };
                    graph.link_with(u, v, delta);
                    edges.push((u, v, delta));
                } else {
                    let (x, y, _) = edges[rng.random(0..edges.len())];
                    let last = edges
                        .iter()
                        .rposition(|&(a, b, _)| (a, b) == (x, y) || (b, a) == (x, y))
                        .unwrap();
                    edges.remove(last);
                    graph.cut(y, x);
                }
                let mut adj = vec![Vec::new(); n];
                for &(x, y, delta) in &edges {
                    adj[x].push((y, delta));
                    adj[y].push((x, delta));
                }
                let mut colors = vec![None; n];
                let mut consistent = true;
                let mut maximum = values[u];
                for start in std::iter::once(u).chain(0..n) {
                    if colors[start].is_some() {
                        continue;
                    }
                    colors[start] = Some(0);
                    let mut stack = vec![(start, 0)];
                    while let Some((x, color)) = stack.pop() {
                        if start == u {
                            maximum = maximum.max(values[x]);
                        }
                        for &(y, delta) in &adj[x] {
                            if let Some(c) = colors[y] {
                                consistent &= c == color ^ delta;
                            } else {
                                colors[y] = Some(color ^ delta);
                                stack.push((y, color ^ delta));
                            }
                        }
                    }
                }
                graph.push_query((u, consistent, maximum));
            }
            graph.solve_with_merger(
                |u| values[u],
                |a, b| *a = (*a).max(*b),
                |state, &(u, consistent, maximum)| {
                    assert_eq!(state.is_consistent(), consistent);
                    assert_eq!(*state.merge_data(u), maximum);
                },
            );
        }
    }
}
