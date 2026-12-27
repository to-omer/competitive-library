use super::*;
use std::{
    cmp::{Ordering, Reverse},
    collections::{BinaryHeap, VecDeque},
    marker::PhantomData,
    ops::Add,
};

pub trait ShortestPathSemiRing {
    type T: Clone + Ord;
    fn source() -> Self::T;
    fn inf() -> Self::T;
    fn mul(x: &Self::T, y: &Self::T) -> Self::T;
    fn add_assign(x: &mut Self::T, y: &Self::T) -> bool;
}

pub struct StandardSp<M>(PhantomData<fn() -> M>);
impl<M> ShortestPathSemiRing for StandardSp<M>
where
    M: Monoid<T: Bounded + Ord>,
{
    type T = M::T;
    #[inline]
    fn source() -> Self::T {
        M::unit()
    }
    #[inline]
    fn inf() -> Self::T {
        M::T::maximum()
    }
    #[inline]
    fn mul(x: &Self::T, y: &Self::T) -> Self::T {
        M::operate(x, y)
    }
    #[inline]
    fn add_assign(x: &mut Self::T, y: &Self::T) -> bool {
        if &*x > y {
            *x = y.clone();
            true
        } else {
            false
        }
    }
}

pub struct OptionSp<M>(PhantomData<fn() -> M>);
impl<M> ShortestPathSemiRing for OptionSp<M>
where
    M: Monoid<T: Ord>,
{
    type T = Option<M::T>;
    #[inline]
    fn source() -> Self::T {
        Some(M::unit())
    }
    #[inline]
    fn inf() -> Self::T {
        None
    }
    #[inline]
    fn mul(x: &Self::T, y: &Self::T) -> Self::T {
        match (x, y) {
            (Some(x), Some(y)) => Some(M::operate(x, y)),
            _ => None,
        }
    }
    #[inline]
    fn add_assign(x: &mut Self::T, y: &Self::T) -> bool {
        if let Some(y) = y {
            if let Some(x) = x {
                if &*x > y {
                    *x = y.clone();
                    true
                } else {
                    false
                }
            } else {
                *x = Some(y.clone());
                true
            }
        } else {
            false
        }
    }
}

pub struct PathFoldingSp<M, S>(PhantomData<fn() -> (M, S)>);
impl<M, S> ShortestPathSemiRing for PathFoldingSp<M, S>
where
    M: Monoid<T: Bounded + Ord>,
    S: SemiRing,
{
    type T = PartialIgnoredOrd<M::T, S::T>;
    #[inline]
    fn source() -> Self::T {
        PartialIgnoredOrd(M::unit(), S::one())
    }
    #[inline]
    fn inf() -> Self::T {
        PartialIgnoredOrd(M::T::maximum(), S::zero())
    }
    #[inline]
    fn mul(x: &Self::T, y: &Self::T) -> Self::T {
        PartialIgnoredOrd(M::operate(&x.0, &y.0), S::mul(&x.1, &y.1))
    }
    #[inline]
    fn add_assign(x: &mut Self::T, y: &Self::T) -> bool {
        match x.0.cmp(&y.0) {
            Ordering::Equal => {
                x.1 = S::add(&x.1, &y.1);
                false
            }
            Ordering::Greater => {
                *x = y.clone();
                true
            }
            _ => false,
        }
    }
}

pub trait DijkstraQueue<K, V>: Default {
    fn push(&mut self, distance: K, vertex: V);
    fn pop(&mut self) -> Option<(K, V)>;
}

impl<K: Ord, V> DijkstraQueue<K, V> for BinaryHeap<PartialIgnoredOrd<Reverse<K>, V>> {
    #[inline]
    fn push(&mut self, distance: K, vertex: V) {
        self.push(PartialIgnoredOrd(Reverse(distance), vertex));
    }

    #[inline]
    fn pop(&mut self) -> Option<(K, V)> {
        self.pop()
            .map(|PartialIgnoredOrd(Reverse(distance), vertex)| (distance, vertex))
    }
}

pub trait ParentPolicy<G>
where
    G: Graph,
{
    type State;
    type Dijkstra: ParentPolicy<G>;
    fn init(graph: &G) -> Self::State;
    fn record_settled(_graph: &G, _state: &mut Self::State, _vertex: G::Vertex) {}
    fn save_parent(graph: &G, state: &mut Self::State, from: G::Vertex, to: G::Vertex);
}

pub trait PathParent<G>: ParentPolicy<G>
where
    G: Graph,
{
    fn extend_reverse_path(
        graph: &G,
        state: &Self::State,
        target: G::Vertex,
        path: &mut Vec<G::Vertex>,
    );
}

pub enum NoParent {}
impl<G> ParentPolicy<G> for NoParent
where
    G: Graph,
{
    type State = ();
    type Dijkstra = Self;
    fn init(_graph: &G) {}
    fn save_parent(_graph: &G, _state: &mut Self::State, _from: G::Vertex, _to: G::Vertex) {}
}

pub struct RecordParent;
impl<G> ParentPolicy<G> for RecordParent
where
    G: Graph + VertexMap<Option<<G as Graph>::Vertex>> + VertexMap<usize>,
{
    type State = <G as VertexMap<Option<<G as Graph>::Vertex>>>::Vmap;
    type Dijkstra = RecordSettledParent;
    fn init(graph: &G) -> Self::State {
        graph.construct_vmap(|| None)
    }
    fn save_parent(graph: &G, state: &mut Self::State, from: G::Vertex, to: G::Vertex) {
        *graph.vmap_get_mut(state, to) = Some(from);
    }
}

impl<G> PathParent<G> for RecordParent
where
    G: Graph + VertexMap<Option<<G as Graph>::Vertex>> + VertexMap<usize>,
{
    fn extend_reverse_path(
        graph: &G,
        state: &Self::State,
        mut cur: G::Vertex,
        path: &mut Vec<G::Vertex>,
    ) {
        while let &Some(parent) = graph.vmap_get(state, cur) {
            path.push(parent);
            cur = parent;
        }
    }
}

pub struct RecordSettledParent;

impl<G> ParentPolicy<G> for RecordSettledParent
where
    G: Graph + VertexMap<usize>,
{
    type State = (<G as VertexMap<usize>>::Vmap, Vec<(usize, G::Vertex)>);
    type Dijkstra = Self;

    fn init(graph: &G) -> Self::State {
        (graph.construct_vmap(|| usize::MAX), Vec::new())
    }

    #[inline]
    fn record_settled(graph: &G, state: &mut Self::State, vertex: G::Vertex) {
        state.1.push((*graph.vmap_get(&state.0, vertex), vertex));
    }

    #[inline]
    fn save_parent(graph: &G, state: &mut Self::State, _from: G::Vertex, to: G::Vertex) {
        *graph.vmap_get_mut(&mut state.0, to) = state.1.len() - 1;
    }
}

impl<G> PathParent<G> for RecordSettledParent
where
    G: Graph + VertexMap<usize>,
{
    fn extend_reverse_path(
        graph: &G,
        state: &Self::State,
        target: G::Vertex,
        path: &mut Vec<G::Vertex>,
    ) {
        let mut index = *graph.vmap_get(&state.0, target);
        while index != usize::MAX {
            let (parent, vertex) = state.1[index];
            path.push(vertex);
            index = parent;
        }
    }
}

pub struct ShortestPathWithParent<G, S, P = RecordParent>
where
    G: Graph + VertexMap<S::T>,
    S: ShortestPathSemiRing,
    P: ParentPolicy<G>,
{
    pub dist: <G as VertexMap<S::T>>::Vmap,
    pub parent: P::State,
}

impl<G, S, P> ShortestPathWithParent<G, S, P>
where
    G: Graph + VertexMap<S::T>,
    S: ShortestPathSemiRing,
    P: PathParent<G>,
{
    pub fn path_to(&self, graph: &G, target: G::Vertex) -> Option<Vec<G::Vertex>> {
        let dist: &S::T = graph.vmap_get(&self.dist, target);
        if dist == &S::inf() {
            return None;
        }
        let mut path = vec![target];
        P::extend_reverse_path(graph, &self.parent, target, &mut path);
        path.reverse();
        Some(path)
    }
}

pub trait ShortestPathExt: Graph {
    fn standard_sp<'a, M>(&'a self) -> ShortestPathBuilder<'a, Self, StandardSp<M>>
    where
        Self: Sized,
        M: Monoid<T: Bounded + Ord>,
    {
        self.sp()
    }

    fn standard_sp_additive<'a, T>(
        &'a self,
    ) -> ShortestPathBuilder<'a, Self, StandardSp<AdditiveOperation<T>>>
    where
        Self: Sized,
        T: Clone + Zero + Add<Output = T> + Bounded + Ord,
    {
        self.sp()
    }

    fn option_sp<'a, M>(&'a self) -> ShortestPathBuilder<'a, Self, OptionSp<M>>
    where
        Self: Sized,
        M: Monoid<T: Ord>,
    {
        self.sp()
    }

    fn option_sp_additive<'a, T>(
        &'a self,
    ) -> ShortestPathBuilder<'a, Self, OptionSp<AdditiveOperation<T>>>
    where
        Self: Sized,
        T: Clone + Zero + Add<Output = T> + Ord,
    {
        self.sp()
    }

    fn path_folding_sp<'a, M, S>(&'a self) -> ShortestPathBuilder<'a, Self, PathFoldingSp<M, S>>
    where
        Self: Sized,
        M: Monoid<T: Bounded + Ord>,
        S: SemiRing,
    {
        self.sp()
    }

    fn path_folding_sp_additive_addmul<'a, T, U>(
        &'a self,
    ) -> ShortestPathBuilder<'a, Self, PathFoldingSp<AdditiveOperation<T>, AddMulOperation<U>>>
    where
        Self: Sized,
        T: Clone + Zero + Add<Output = T> + Bounded + Ord,
        U: DotProduct + One,
    {
        self.sp()
    }

    fn sp<'a, S>(&'a self) -> ShortestPathBuilder<'a, Self, S>
    where
        Self: Sized,
        S: ShortestPathSemiRing,
    {
        ShortestPathBuilder {
            graph: self,
            _marker: PhantomData,
        }
    }
}
impl<G> ShortestPathExt for G where G: Graph + ?Sized {}

pub struct ShortestPathBuilder<
    'a,
    G,
    S,
    P = NoParent,
    Q = BinaryHeap<
        PartialIgnoredOrd<Reverse<<S as ShortestPathSemiRing>::T>, <G as Graph>::Vertex>,
    >,
> where
    G: Graph,
    S: ShortestPathSemiRing,
    P: ParentPolicy<G>,
{
    graph: &'a G,
    // The marker only carries the policy types.
    #[allow(clippy::type_complexity)]
    _marker: PhantomData<fn() -> (S, P, Q)>,
}

impl<'a, G, S, P, Q> ShortestPathBuilder<'a, G, S, P, Q>
where
    G: Graph,
    S: ShortestPathSemiRing,
    P: ParentPolicy<G>,
{
    pub fn with_queue<R>(self) -> ShortestPathBuilder<'a, G, S, P, R>
    where
        R: DijkstraQueue<S::T, G::Vertex>,
    {
        ShortestPathBuilder {
            graph: self.graph,
            _marker: PhantomData,
        }
    }

    fn bfs_distance_core<M, I>(&self, sources: I, weight: &M) -> ShortestPathWithParent<G, S, P>
    where
        G: VertexMap<S::T>,
        M: Fn(G::Label) -> S::T + ?Sized,
        I: IntoIterator<Item = G::Vertex>,
    {
        let graph = self.graph;
        let mut dist = graph.construct_vmap(S::inf);
        let mut parent = P::init(graph);
        let mut deq = VecDeque::new();
        for source in sources.into_iter() {
            *graph.vmap_get_mut(&mut dist, source) = S::source();
            deq.push_back(source);
        }
        let zero = S::source();
        while let Some(u) = deq.pop_front() {
            for neighbor in graph.neighbors(u) {
                let v = neighbor.to;
                let w = weight(neighbor.label);
                let nd = S::mul(graph.vmap_get(&dist, u), &w);
                if S::add_assign(graph.vmap_get_mut(&mut dist, v), &nd) {
                    P::save_parent(graph, &mut parent, u, v);
                    if w == zero {
                        deq.push_front(v);
                    } else {
                        deq.push_back(v);
                    }
                }
            }
        }
        ShortestPathWithParent { dist, parent }
    }

    fn dijkstra_core<M, I>(
        &self,
        sources: I,
        weight: &M,
        mut stop: impl FnMut(G::Vertex) -> bool,
    ) -> ShortestPathWithParent<G, S, P::Dijkstra>
    where
        G: VertexMap<S::T>,
        M: Fn(G::Label) -> S::T + ?Sized,
        I: IntoIterator<Item = G::Vertex>,
        Q: DijkstraQueue<S::T, G::Vertex>,
    {
        let graph = self.graph;
        let mut dist = graph.construct_vmap(S::inf);
        let mut parent = P::Dijkstra::init(graph);
        let mut heap = Q::default();
        for source in sources.into_iter() {
            *graph.vmap_get_mut(&mut dist, source) = S::source();
            heap.push(S::source(), source);
        }
        while let Some((d, u)) = heap.pop() {
            let current = graph.vmap_get(&dist, u);
            if current != &d {
                continue;
            }
            if stop(u) {
                break;
            }
            P::Dijkstra::record_settled(graph, &mut parent, u);
            let d = current.clone();
            for neighbor in graph.neighbors(u) {
                let v = neighbor.to;
                let weight = weight(neighbor.label);
                let nd = S::mul(&d, &weight);
                if S::add_assign(graph.vmap_get_mut(&mut dist, v), &nd) {
                    P::Dijkstra::save_parent(graph, &mut parent, u, v);
                    heap.push(nd, v);
                }
            }
        }
        ShortestPathWithParent { dist, parent }
    }

    fn bellman_ford_core<M, I>(
        &self,
        sources: I,
        weight: &M,
    ) -> Option<ShortestPathWithParent<G, S, P>>
    where
        G: VertexMap<S::T> + VertexMap<u8>,
        M: Fn(G::Label) -> S::T + ?Sized,
        I: IntoIterator<Item = G::Vertex>,
        P: ParentPolicy<G>,
    {
        let graph = self.graph;
        let mut dist = graph.construct_vmap(S::inf);
        let mut parent = P::init(graph);
        let mut relax = |dist: &mut _, u, d: &S::T, edge: Neighbor<G::Vertex, G::Label>| {
            let nd = S::mul(d, &weight(edge.label));
            S::add_assign(graph.vmap_get_mut(dist, edge.to), &nd).then(|| {
                P::save_parent(graph, &mut parent, u, edge.to);
                nd
            })
        };

        const UNSEEN: u8 = 0;
        const IDLE: u8 = 1;
        const QUEUED: u8 = 2;
        const ACTIVE: u8 = 3;
        const DONE: u8 = 4;
        const UPDATED: u8 = 5;
        let n = graph.vsize();
        let mut state = graph.construct_vmap(|| UNSEEN);
        let mut fresh = VecDeque::with_capacity(n);
        let mut retry = VecDeque::with_capacity(n);
        for u in sources {
            let status: &mut u8 = graph.vmap_get_mut(&mut state, u);
            if *status == UNSEEN {
                *status = QUEUED;
                fresh.push_back(u);
                graph.vmap_set(&mut dist, u, S::source());
            }
        }

        // After each level of first visits, propagate improvements through the
        // explored region. The queue alone is slow on some graphs, so leave the
        // rest to the rounds below once rescans cost too much.
        let mut roots = Vec::new();
        let mut left = 0;
        let mut seen = 0;
        let mut rescans = 0;
        loop {
            if left == 0 && retry.is_empty() {
                left = fresh.len();
            }
            let first = left != 0;
            let u = if first {
                left -= 1;
                seen += 1;
                fresh.pop_front().unwrap()
            } else {
                let Some(u) = retry.pop_front() else { break };
                let limit = if fresh.is_empty() {
                    2
                } else {
                    (n / 32).min(256)
                };
                if rescans > limit * seen {
                    roots.push(u);
                    continue;
                }
                u
            };
            let d: &S::T = graph.vmap_get(&dist, u);
            let d = d.clone();
            for neighbor in graph.neighbors(u) {
                rescans += usize::from(!first);
                let v = neighbor.to;
                let Some(nd) = relax(&mut dist, u, &d, neighbor) else {
                    continue;
                };
                if u == v {
                    return None;
                }
                let status: &mut u8 = graph.vmap_get_mut(&mut state, v);
                let unseen = *status == UNSEEN;
                if !unseen && *status != IDLE {
                    continue;
                }
                *status = QUEUED;
                let prioritize = if unseen { nd >= d } else { !fresh.is_empty() };
                let queue = if unseen { &mut fresh } else { &mut retry };
                let closer = |&x| &nd < graph.vmap_get(&dist, x);
                if prioritize && queue.front().is_some_and(closer) {
                    queue.push_front(v);
                } else {
                    queue.push_back(v);
                }
            }
            graph.vmap_set(&mut state, u, IDLE);
        }

        // Scan each vertex at most once per round. Revisit improved vertices
        // in reverse finishing order in the next round. Each round fixes one more
        // vertex of every shortest path, so n rounds suffice.
        let mut order = Vec::new();
        let mut path = Vec::new();
        for _ in 0..n {
            if roots.is_empty() {
                break;
            }
            while let Some(mut u) = roots.pop() {
                let status: &mut u8 = graph.vmap_get_mut(&mut state, u);
                if *status != QUEUED {
                    continue;
                }
                *status = ACTIVE;
                let mut neighbors = graph.neighbors(u);
                let d: &S::T = graph.vmap_get(&dist, u);
                let mut d = d.clone();
                'visit: loop {
                    for neighbor in neighbors.by_ref() {
                        let v = neighbor.to;
                        let Some(nd) = relax(&mut dist, u, &d, neighbor) else {
                            continue;
                        };
                        let status: &mut u8 = graph.vmap_get_mut(&mut state, v);
                        match *status {
                            // Every edge on the active path just improved its target.
                            ACTIVE => return None,
                            DONE | UPDATED => *status = UPDATED,
                            _ => {
                                *status = ACTIVE;
                                path.push((u, neighbors, d));
                                (u, neighbors, d) = (v, graph.neighbors(v), nd);
                                continue 'visit;
                            }
                        }
                    }
                    graph.vmap_set(&mut state, u, DONE);
                    order.push(u);
                    let Some(frame) = path.pop() else { break };
                    (u, neighbors, d) = frame;
                }
            }
            for u in order.drain(..) {
                let status: &mut u8 = graph.vmap_get_mut(&mut state, u);
                if *status == UPDATED {
                    roots.push(u);
                    *status = QUEUED;
                } else {
                    *status = IDLE;
                }
            }
        }
        roots
            .is_empty()
            .then_some(ShortestPathWithParent { dist, parent })
    }
}

impl<'a, G, S, Q> ShortestPathBuilder<'a, G, S, NoParent, Q>
where
    G: Graph,
    S: ShortestPathSemiRing,
{
    pub fn with_parent(self) -> ShortestPathBuilder<'a, G, S, RecordParent, Q>
    where
        G: VertexMap<Option<<G as Graph>::Vertex>> + VertexMap<usize>,
    {
        ShortestPathBuilder {
            graph: self.graph,
            _marker: PhantomData,
        }
    }

    /// 0-1 BFS, in linear time if every weight is zero or one. Otherwise use
    /// `dijkstra`, or `bellman_ford` for negative weights.
    pub fn bfs_distance<M, I>(&self, sources: I, weight: M) -> <G as VertexMap<S::T>>::Vmap
    where
        G: VertexMap<S::T>,
        M: Fn(G::Label) -> S::T,
        I: IntoIterator<Item = G::Vertex>,
    {
        self.bfs_distance_core(sources, &weight).dist
    }

    pub fn dijkstra<M, I>(&self, sources: I, weight: M) -> <G as VertexMap<S::T>>::Vmap
    where
        G: VertexMap<S::T>,
        M: Fn(G::Label) -> S::T,
        I: IntoIterator<Item = G::Vertex>,
        Q: DijkstraQueue<S::T, G::Vertex>,
    {
        self.dijkstra_core(sources, &weight, |_| false).dist
    }

    /// SPFA with an O(nm) worst case, for weights that may be negative.
    /// Returns `None` if a negative cycle is reachable.
    pub fn bellman_ford<M, I>(&self, sources: I, weight: M) -> Option<<G as VertexMap<S::T>>::Vmap>
    where
        G: VertexMap<S::T> + VertexMap<u8>,
        M: Fn(G::Label) -> S::T,
        I: IntoIterator<Item = G::Vertex>,
    {
        self.bellman_ford_core(sources, &weight).map(|sp| sp.dist)
    }

    pub fn warshall_floyd_ap<M>(
        &self,
        weight: M,
    ) -> <G as VertexMap<<G as VertexMap<S::T>>::Vmap>>::Vmap
    where
        G: VertexMap<S::T, Vmap: Clone>
            + VertexMap<<G as VertexMap<S::T>>::Vmap>
            + VertexMap<usize>,
        M: Fn(G::Label) -> S::T,
    {
        let graph = self.graph;
        let mut values = self.warshall_floyd_matrix(weight).into_iter();
        let mut dist = graph.construct_vmap(|| graph.construct_vmap(S::inf));
        for u in graph.vertices() {
            let row = graph.vmap_get_mut(&mut dist, u);
            for v in graph.vertices() {
                graph.vmap_set(row, v, values.next().unwrap());
            }
        }
        dist
    }

    /// Row-major all-pairs distances in `vertices()` order.
    #[inline(always)]
    pub fn warshall_floyd_matrix<M>(&self, weight: M) -> Vec<S::T>
    where
        G: VertexMap<usize>,
        M: Fn(G::Label) -> S::T,
    {
        let graph = self.graph;
        let n = graph.vsize();
        let inf = S::inf();
        let mut dist = vec![inf.clone(); n * n];
        let mut index = graph.construct_vmap(|| 0usize);
        for (i, u) in graph.vertices().enumerate() {
            graph.vmap_set(&mut index, u, i);
        }
        for (i, u) in graph.vertices().enumerate() {
            let row = &mut dist[i * n..][..n];
            row[i] = S::source();
            for edge in graph.neighbors(u) {
                let j = *graph.vmap_get(&index, edge.to);
                S::add_assign(&mut row[j], &weight(edge.label));
            }
        }
        let mut pivot = vec![inf.clone(); n];
        for k in 0..n {
            pivot.clone_from_slice(&dist[k * n..][..n]);
            for row in dist.chunks_exact_mut(n) {
                let a = row[k].clone();
                if a == inf {
                    continue;
                }
                for (d, b) in row.iter_mut().zip(&pivot) {
                    let mut best = d.clone();
                    if *b != inf {
                        S::add_assign(&mut best, &S::mul(&a, b));
                    }
                    *d = best;
                }
            }
        }
        dist
    }
}

impl<'a, G, S, Q> ShortestPathBuilder<'a, G, S, RecordParent, Q>
where
    G: Graph + VertexMap<Option<<G as Graph>::Vertex>> + VertexMap<usize>,
    S: ShortestPathSemiRing,
{
    /// 0-1 BFS, in linear time if every weight is zero or one. Otherwise use
    /// `dijkstra`, or `bellman_ford` for negative weights.
    pub fn bfs_distance<M, I>(&self, sources: I, weight: M) -> ShortestPathWithParent<G, S>
    where
        G: VertexMap<S::T>,
        M: Fn(G::Label) -> S::T,
        I: IntoIterator<Item = G::Vertex>,
    {
        self.bfs_distance_core(sources, &weight)
    }

    pub fn dijkstra<M, I>(
        &self,
        sources: I,
        weight: M,
    ) -> ShortestPathWithParent<G, S, RecordSettledParent>
    where
        G: VertexMap<S::T>,
        M: Fn(G::Label) -> S::T,
        I: IntoIterator<Item = G::Vertex>,
        Q: DijkstraQueue<S::T, G::Vertex>,
    {
        self.dijkstra_core(sources, &weight, |_| false)
    }

    /// SPFA with an O(nm) worst case, for weights that may be negative.
    /// Returns `None` if a negative cycle is reachable.
    pub fn bellman_ford<M, I>(&self, sources: I, weight: M) -> Option<ShortestPathWithParent<G, S>>
    where
        G: VertexMap<S::T> + VertexMap<u8>,
        M: Fn(G::Label) -> S::T,
        I: IntoIterator<Item = G::Vertex>,
    {
        self.bellman_ford_core(sources, &weight)
    }
}

impl<'a, G, M, P, Q> ShortestPathBuilder<'a, G, StandardSp<M>, P, Q>
where
    G: Graph,
    M: Monoid<T: Bounded + Ord>,
    P: ParentPolicy<G>,
{
    /// Distances other than the target may remain tentative.
    pub fn dijkstra_to<W, I>(
        &self,
        sources: I,
        target: G::Vertex,
        weight: W,
    ) -> ShortestPathWithParent<G, StandardSp<M>, P::Dijkstra>
    where
        G: VertexMap<M::T>,
        W: Fn(G::Label) -> M::T,
        I: IntoIterator<Item = G::Vertex>,
        Q: DijkstraQueue<M::T, G::Vertex>,
    {
        self.dijkstra_core(sources, &weight, |u| u == target)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        num::Saturating,
        rand,
        tools::{PartialOrdExt, Xorshift, testutil::simple_graphs},
    };
    use std::{collections::HashMap, iter::once};

    #[test]
    fn test_shortest_path() {
        struct Label(usize);

        let graph = DirectedSparseGraph::from_edges(3, vec![(0, 0), (0, 1), (1, 0)]);
        assert_eq!(
            graph.option_sp_additive().warshall_floyd_ap(|_| Some(0i64)),
            vec![
                vec![Some(0), Some(0), None],
                vec![Some(0), Some(0), None],
                vec![None, None, Some(0)],
            ]
        );
        let mut rng = Xorshift::default();
        for _ in 0..100 {
            rand!(rng, n: 1..30, m: 0..80, edges: [(0..n, 0..n); m], w: [0..100_000i64; m]);
            let g = DirectedSparseGraph::from_edges(n, edges.clone());
            let closure = UsizeGraph::new(n, |u| {
                edges
                    .iter()
                    .enumerate()
                    .filter(move |&(_, &(from, _))| from == u)
                    .map(|(eid, &(_, to))| (to, Label(eid)))
            });
            let weight: &dyn Fn(usize) -> Option<i64> = &|eid| Some(w[eid]);
            let dijkstra: Vec<_> = (0..n)
                .map(|src| g.option_sp_additive().dijkstra([src], weight))
                .collect();
            let closure_dijkstra: Vec<_> = (0..n)
                .map(|src| {
                    closure
                        .option_sp_additive()
                        .dijkstra([src], |label| Some(w[label.0]))
                })
                .collect();
            let bellman_ford: Vec<_> = (0..n)
                .map(|src| {
                    g.option_sp_additive()
                        .bellman_ford([src], |eid| Some(w[eid]))
                        .unwrap()
                })
                .collect();
            let warshall_floyd = g.option_sp_additive().warshall_floyd_ap(|eid| Some(w[eid]));
            assert_eq!(dijkstra, closure_dijkstra);
            assert_eq!(dijkstra, bellman_ford);
            assert_eq!(dijkstra, warshall_floyd);
            let mut cost: HashMap<_, _> = HashMap::new();
            for (&(u, v), &w) in edges.iter().zip(w.iter()) {
                cost.entry((u, v)).or_insert(w as u64).chmin(w as u64);
            }
            for (target, (&first, &last)) in dijkstra[0].iter().zip(&dijkstra[n - 1]).enumerate() {
                let point = g
                    .standard_sp_additive()
                    .dijkstra_to([0, n - 1], target, |eid| w[eid] as u64);
                let expected = [first, last]
                    .into_iter()
                    .flatten()
                    .min()
                    .map_or(u64::MAX, |distance| distance as u64);
                assert_eq!(point.dist[target], expected);
                let radix = g
                    .standard_sp_additive()
                    .with_parent()
                    .with_queue::<RadixHeapU64<_>>()
                    .dijkstra_to([0, n - 1], target, |eid| w[eid] as u64);
                assert_eq!(radix.dist[target], expected);
                let path = radix.path_to(&g, target);
                assert_eq!(path.is_some(), expected != u64::MAX);
                if let Some(path) = path {
                    assert!([0, n - 1].contains(&path[0]));
                    assert_eq!(path.last(), Some(&target));
                    assert_eq!(
                        path.windows(2).map(|w| cost[&(w[0], w[1])]).sum::<u64>(),
                        expected
                    );
                }
            }
        }
    }

    #[test]
    fn test_bfs_distance() {
        let mut rng = Xorshift::default();
        for _ in 0..100 {
            rand!(rng, n: 1..100, m: 1..200, edges: [(0..n, 0..n); m], ub: 0..=1i64, w: [0..=ub * 100_000i64; m]);
            let g = DirectedSparseGraph::from_edges(n, edges);
            let bfs: Vec<_> = (0..n)
                .map(|src| {
                    g.option_sp_additive()
                        .bfs_distance([src], |eid| Some(w[eid]))
                })
                .collect();
            let warshall_floyd = g.option_sp_additive().warshall_floyd_ap(|eid| Some(w[eid]));
            assert_eq!(bfs, warshall_floyd);
        }
    }

    #[test]
    fn test_shortest_path_with_parent() {
        let mut rng = Xorshift::default();
        for _ in 0..100 {
            rand!(rng, n: 1..100, m: 1..200, edges: [(0..n, 0..n); m], ub: 0..=1i64, w: [0..=ub * 100_000i64; m]);
            let mut cost: HashMap<_, _> = HashMap::new();
            for (&(u, v), &w) in edges.iter().zip(w.iter()) {
                cost.entry((u, v)).or_insert(w).chmin(w);
            }
            let g = DirectedSparseGraph::from_edges(n, edges);
            for src in 0..n {
                let bfs = g
                    .option_sp_additive()
                    .with_parent()
                    .bfs_distance([src], |eid| Some(w[eid]));
                let dijkstra = g
                    .option_sp_additive()
                    .with_parent()
                    .dijkstra([src], |eid| Some(w[eid]));
                let bellman_ford = g
                    .option_sp_additive()
                    .with_parent()
                    .bellman_ford([src], |eid| Some(w[eid]))
                    .unwrap();
                let dist = g.option_sp_additive().dijkstra([src], |eid| Some(w[eid]));
                assert_eq!(bfs.dist, dist);
                assert_eq!(dijkstra.dist, dist);
                assert_eq!(bellman_ford.dist, dist);
                for (target, &dist) in dist.iter().enumerate() {
                    let point =
                        g.standard_sp_additive()
                            .with_parent()
                            .dijkstra_to([src], target, |eid| w[eid] as u64);
                    assert_eq!(
                        point.dist[target],
                        dist.map_or(u64::MAX, |distance| distance as u64)
                    );
                    let path = point.path_to(&g, target);
                    assert_eq!(path.is_some(), dist.is_some());
                    if let Some(path) = path {
                        assert_eq!(path.first(), Some(&src));
                        assert_eq!(path.last(), Some(&target));
                        assert_eq!(
                            point.dist[target],
                            path.windows(2).map(|w| cost[&(w[0], w[1])] as u64).sum()
                        );
                    }
                    match dist {
                        None => {
                            assert!(bfs.path_to(&g, target).is_none());
                            assert!(dijkstra.path_to(&g, target).is_none());
                            assert!(bellman_ford.path_to(&g, target).is_none());
                        }
                        Some(dist) => {
                            let path_bfs = bfs.path_to(&g, target).unwrap();
                            assert_eq!(*path_bfs.first().unwrap(), src);
                            assert_eq!(*path_bfs.last().unwrap(), target);
                            assert_eq!(
                                path_bfs
                                    .windows(2)
                                    .map(|w| cost[&(w[0], w[1])])
                                    .sum::<i64>(),
                                dist
                            );
                            let path_dijkstra = dijkstra.path_to(&g, target).unwrap();
                            assert_eq!(*path_dijkstra.first().unwrap(), src);
                            assert_eq!(*path_dijkstra.last().unwrap(), target);
                            assert_eq!(
                                path_dijkstra
                                    .windows(2)
                                    .map(|w| cost[&(w[0], w[1])])
                                    .sum::<i64>(),
                                dist
                            );
                            let path_bellman_ford = bellman_ford.path_to(&g, target).unwrap();
                            assert_eq!(*path_bellman_ford.first().unwrap(), src);
                            assert_eq!(*path_bellman_ford.last().unwrap(), target);
                            assert_eq!(
                                path_bellman_ford
                                    .windows(2)
                                    .map(|w| cost[&(w[0], w[1])])
                                    .sum::<i64>(),
                                dist
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn test_path_folding() {
        const N: usize = 5;
        for n in 1..=N {
            for edges in simple_graphs(n) {
                let graph = DirectedSparseGraph::from_edges(n, edges.clone());
                for src in 0..n {
                    let mut expected = vec![(usize::MAX, 0u64); n];
                    expected[src] = (0, 1);
                    for u in 0..n {
                        if expected[u].0 == usize::MAX {
                            continue;
                        }
                        for &(_, v) in edges.iter().filter(|&&(from, _)| from == u) {
                            let nd = expected[u].0 + 1;
                            if nd < expected[v].0 {
                                expected[v] = (nd, expected[u].1);
                            } else if nd == expected[v].0 {
                                expected[v].1 += expected[u].1;
                            }
                        }
                    }
                    let actual = graph
                        .path_folding_sp_additive_addmul()
                        .dijkstra([src], |_| PartialIgnoredOrd(Saturating(1usize), 1u64));
                    for (actual, expected) in actual.iter().zip(expected) {
                        assert_eq!(actual.0, Saturating(expected.0));
                        assert_eq!(actual.1, expected.1);
                    }
                }
            }
        }

        let mut rng = Xorshift::default();
        for _ in 0..1000 {
            let n = rng.random(1..=12);
            let mut edges = Vec::new();
            for u in 0..n {
                for v in u + 1..n {
                    if rng.random(0..2) == 0 {
                        edges.push((u, v));
                    }
                }
            }
            let weights: Vec<usize> = rng.random_iter(1..=10).take(edges.len()).collect();
            let graph = DirectedSparseGraph::from_edges(n, edges.clone());
            let src = rng.random(0..n);
            let mut paths = vec![(src, 0)];
            let mut expected = vec![(usize::MAX, 0u64); n];
            while let Some((u, distance)) = paths.pop() {
                if distance < expected[u].0 {
                    expected[u] = (distance, 1);
                } else if distance == expected[u].0 {
                    expected[u].1 += 1;
                }
                for (eid, &(_, v)) in edges
                    .iter()
                    .enumerate()
                    .filter(|&(_, &(from, _))| from == u)
                {
                    paths.push((v, distance + weights[eid]));
                }
            }
            let actual = graph
                .path_folding_sp_additive_addmul()
                .dijkstra([src], |eid| {
                    PartialIgnoredOrd(Saturating(weights[eid]), 1u64)
                });
            for (actual, expected) in actual.iter().zip(expected) {
                assert_eq!(actual.0, Saturating(expected.0));
                assert_eq!(actual.1, expected.1);
            }
        }
    }

    #[test]
    fn test_bellman_ford() {
        let mut rng = Xorshift::default();
        // Takes four rounds after the queue gives up.
        let edges = vec![
            (0, 3, 0),
            (2, 3, 1),
            (0, 5, -4),
            (5, 1, 0),
            (4, 2, -1),
            (3, 4, 0),
            (4, 2, 0),
            (3, 2, 1),
            (0, 2, -2),
            (0, 1, 1),
            (1, 3, 0),
            (2, 1, 1),
            (2, 4, 1),
        ];
        let sampled = (0..100_000).map(|i| {
            // From 32 vertices on, rescans are allowed while unvisited vertices remain.
            let n: usize = rng.random(if i % 100 == 0 { 32..=40 } else { 0..=10 });
            rand!(
                rng, m: 0..=4 * n, k: 0..=n.min(3), sources: [0..n; k], low: -2..=0i64, large: 0..=1i64,
                potential: [0..=20 + 2000 * large; n], edges: [(0..n, 0..n, low..=10 + 1000 * large); m],
            );
            // Potentials make edges negative without changing the cycle weights.
            let edges: Vec<_> = edges
                .into_iter()
                .map(|(u, v, w)| (u, v, w + potential[v] - potential[u]))
                .collect();
            (n, sources, edges)
        });
        for (n, sources, edges) in once((6, vec![0], edges)).chain(sampled) {
            let mut dist = vec![i64::MAX; n];
            for &s in &sources {
                dist[s] = 0;
            }
            let mut changed = false;
            for _ in 0..n {
                let prev = dist.clone();
                for &(u, v, w) in &edges {
                    if prev[u] != i64::MAX {
                        dist[v] = dist[v].min(prev[u] + w);
                    }
                }
                changed = dist != prev;
                if !changed {
                    break;
                }
            }
            let g =
                DirectedSparseGraph::from_edges(n, edges.iter().map(|&(u, v, _)| (u, v)).collect());
            let sp = g.standard_sp_additive();
            let actual = sp.bellman_ford(sources.iter().copied(), |i| edges[i].2);
            assert_eq!(actual, (!changed).then_some(dist));
            let paths = sp
                .with_parent()
                .bellman_ford(sources.iter().copied(), |i| edges[i].2);
            assert_eq!(paths.is_none(), changed);
            if let Some(paths) = paths {
                for (v, &d) in actual.unwrap().iter().enumerate() {
                    let Some(path) = paths.path_to(&g, v) else {
                        assert_eq!(d, i64::MAX);
                        continue;
                    };
                    assert!(sources.contains(&path[0]));
                    assert_eq!(path.last(), Some(&v));
                    let cost: i64 = path
                        .windows(2)
                        .map(|p| {
                            edges
                                .iter()
                                .filter(|&&(a, b, _)| [a, b] == p)
                                .map(|e| e.2)
                                .min()
                                .unwrap()
                        })
                        .sum();
                    assert_eq!(cost, d);
                }
            }
        }
    }
}
