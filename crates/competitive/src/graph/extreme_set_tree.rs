use super::{FibHashMap, UndirectedEdgeListGraph, UnionFind};
use std::{cmp::Reverse, collections::BinaryHeap};

impl UndirectedEdgeListGraph {
    /// Builds the inclusion tree of extreme sets of a nonempty undirected graph.
    /// A set is extreme if every proper nonempty subset has a strictly larger boundary.
    /// Leaves 0..n represent single vertices. The root (all vertices) is always included.
    /// Returns each nonroot node's parent and each node's boundary weight. Parents follow children.
    /// `weight` maps edge indices to weights.
    pub fn extreme_set_tree(&self, weight: impl Fn(usize) -> u64) -> (Vec<usize>, Vec<u128>) {
        let n = self.vertices_size();
        assert!(n > 0);
        let mut components = UnionFind::new(n);
        let mut weights = FibHashMap::default();
        let mut degree = vec![0; n];
        for (i, &(u, v)) in self.edges().enumerate() {
            let w = weight(i);
            if u != v && w != 0 {
                let w = u128::from(w);
                *weights.entry((u.min(v), u.max(v))).or_default() += w;
                degree[u] += w;
                degree[v] += w;
                components.unite(u, v);
            }
        }
        let mut members = vec![Vec::new(); n];
        let mut local = vec![0; n];
        for (v, index) in local.iter_mut().enumerate() {
            let group = &mut members[components.find_root(v)];
            *index = group.len();
            group.push(v);
        }
        let mut groups = vec![Vec::new(); n];
        for ((u, v), w) in weights {
            groups[components.find_root(u)].push((local[u], local[v], w));
        }
        let mut tree = ExtremeSetTreeBuilder {
            parent: vec![0; n],
            min_boundary: degree.clone(),
            boundary: degree,
            retained: vec![true; n],
        };
        let mut roots = Vec::new();
        for (vertices, edges) in members.into_iter().zip(groups) {
            if vertices.is_empty() {
                continue;
            }
            let root = if edges.len() + 1 == vertices.len() {
                tree.contract_tree(vertices, edges)
            } else {
                tree.contract_graph(vertices, edges)
            };
            roots.push(root);
        }
        tree.finish(roots)
    }

    /// Returns the weight of a global minimum cut of an undirected graph and one side of it,
    /// or `None` for fewer than two vertices. `weight` maps edge indices to weights.
    pub fn global_minimum_cut(&self, weight: impl Fn(usize) -> u64) -> Option<(u128, Vec<bool>)> {
        let n = self.vertices_size();
        if n < 2 {
            return None;
        }
        if n <= 20 || n <= 128 && self.edges_size() * 4 >= n * n {
            return Some(stoer_wagner(self, weight));
        }
        let (parent, boundary) = self.extreme_set_tree(weight);
        // An inclusion-minimal side of a minimum cut is extreme.
        let best = (0..parent.len()).min_by_key(|&v| boundary[v]).unwrap();
        let mut side = vec![false; boundary.len()];
        side[best] = true;
        for v in (0..best).rev() {
            side[v] = side[parent[v]];
        }
        side.truncate(n);
        Some((boundary[best], side))
    }
}

fn stoer_wagner(
    graph: &UndirectedEdgeListGraph,
    weight: impl Fn(usize) -> u64,
) -> (u128, Vec<bool>) {
    let n = graph.vertices_size();
    let mut matrix = vec![0; n * n];
    for (i, &(u, v)) in graph.edges().enumerate() {
        let w = weight(i);
        if u != v {
            matrix[u * n + v] += u128::from(w);
            matrix[v * n + u] += u128::from(w);
        }
    }
    let mut members: Vec<u128> = (0..n).map(|v| 1 << v).collect();
    let mut active: Vec<_> = (0..n).collect();
    let mut pending = Vec::new();
    let mut best = (u128::MAX, 0);
    while active.len() > 1 {
        // The last vertex of a maximum adjacency order forms a minimum cut between the last two.
        pending.clear();
        pending.extend(active[1..].iter().map(|&v| (0, v)));
        let mut u = active[0];
        let (cut, v) = loop {
            let row = &matrix[u * n..][..n];
            let (mut index, mut max) = (0, 0);
            for (i, (weight, v)) in pending.iter_mut().enumerate() {
                *weight += row[*v];
                if *weight > max {
                    (index, max) = (i, *weight);
                }
            }
            let next = pending.swap_remove(index);
            if pending.is_empty() {
                break next;
            }
            u = next.1;
        };
        if cut < best.0 {
            best = (cut, members[v]);
        }
        members[u] |= members[v];
        active.retain(|&x| x != v);
        for &x in &active {
            if x != u {
                matrix[u * n + x] += matrix[v * n + x];
                matrix[x * n + u] = matrix[u * n + x];
            }
        }
    }
    (best.0, (0..n).map(|v| best.1 >> v & 1 != 0).collect())
}

struct ExtremeSetTreeBuilder {
    parent: Vec<usize>,
    boundary: Vec<u128>,
    min_boundary: Vec<u128>,
    retained: Vec<bool>,
}

impl ExtremeSetTreeBuilder {
    fn join(&mut self, a: usize, b: usize, weight: u128) -> usize {
        let v = self.boundary.len();
        self.parent[a] = v;
        self.parent[b] = v;
        self.parent.push(0);
        let cut = (self.boundary[a] - weight) + (self.boundary[b] - weight);
        let below = self.min_boundary[a].min(self.min_boundary[b]);
        self.boundary.push(cut);
        self.min_boundary.push(cut.min(below));
        self.retained.push(cut < below);
        v
    }

    fn contract_tree(
        &mut self,
        mut node: Vec<usize>,
        mut edges: Vec<(usize, usize, u128)>,
    ) -> usize {
        // Every internal edge of an extreme subtree outweighs each of its boundary edges.
        edges.sort_unstable_by_key(|&(_, _, w)| Reverse(w));
        let mut components = UnionFind::new(node.len());
        for (u, v, w) in edges {
            let a = components.find_root(u);
            let b = components.find_root(v);
            let merged = self.join(node[a], node[b], w);
            components.unite(a, b);
            node[components.find_root(a)] = merged;
        }
        node[components.find_root(0)]
    }

    fn contract_graph(&mut self, mut node: Vec<usize>, edges: Vec<(usize, usize, u128)>) -> usize {
        let mut adj = vec![FibHashMap::default(); node.len()];
        for (u, v, w) in edges {
            adj[u].insert(v, w);
            adj[v].insert(u, w);
        }
        let mut pairs = Vec::new();
        for (u, row) in adj.iter().enumerate() {
            for (&v, &w) in row {
                if u < v && self.is_dominant_edge(node[u], node[v], w) {
                    pairs.push((u, v));
                }
            }
        }
        while let Some((u, v)) = pairs.pop() {
            if let Some(&w) = adj[u].get(&v)
                && self.is_dominant_edge(node[u], node[v], w)
            {
                let a = self.contract(&mut node, &mut adj, u, v);
                for (&b, &w) in &adj[a] {
                    if self.is_dominant_edge(node[a], node[b], w) {
                        pairs.push((a, b));
                    }
                }
            }
        }
        let mut order = MinimumDegreeOrder::new(&node, &self.boundary, &adj);
        while order.vertices.len() > 1 {
            let a = order.vertices.pop().unwrap();
            let b = order.vertices.pop().unwrap();
            let a = self.contract(&mut node, &mut adj, a, b);
            order.push_merged(a, order.removal_degree[b], &node, &adj);
        }
        node[order.vertices[0]]
    }

    fn is_dominant_edge(&self, a: usize, b: usize, w: u128) -> bool {
        // Deleting the separated endpoint from a nonsingleton cut cannot increase its boundary.
        w >= self.boundary[a].max(self.boundary[b]) - w
    }

    fn contract(
        &mut self,
        node: &mut [usize],
        adj: &mut [FibHashMap<usize, u128>],
        mut a: usize,
        mut b: usize,
    ) -> usize {
        if adj[a].len() < adj[b].len() {
            std::mem::swap(&mut a, &mut b);
        }
        let internal = adj[a].remove(&b).unwrap_or(0);
        adj[b].remove(&a);
        node[a] = self.join(node[a], node[b], internal);
        node[b] = usize::MAX;
        for (v, w) in std::mem::take(&mut adj[b]) {
            adj[v].remove(&b);
            *adj[a].entry(v).or_default() += w;
            *adj[v].entry(a).or_default() += w;
        }
        a
    }

    fn finish(mut self, roots: Vec<usize>) -> (Vec<usize>, Vec<u128>) {
        if roots.len() == 1 {
            self.parent.pop();
        } else {
            let root = self.boundary.len();
            for v in roots {
                self.parent[v] = root;
            }
            self.boundary.push(0);
            self.retained.push(true);
        }
        let Self {
            mut parent,
            mut boundary,
            retained,
            ..
        } = self;
        let mut next = 0;
        let mut id: Vec<_> = retained
            .iter()
            .map(|&keep| {
                let i = next;
                next += usize::from(keep);
                i
            })
            .collect();
        for (v, p) in parent.iter_mut().enumerate().rev() {
            *p = id[*p];
            if !retained[v] {
                id[v] = *p;
            }
        }
        let mut keep = retained.iter();
        parent.retain(|_| *keep.next().unwrap());
        let mut keep = retained.into_iter();
        boundary.retain(|_| keep.next().unwrap());
        (parent, boundary)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PeelState {
    Waiting,
    Active,
    Removed,
}

struct MinimumDegreeOrder {
    vertices: Vec<usize>,
    removal_degree: Vec<u128>,
    position: Vec<usize>,
    residual: Vec<u128>,
    heap: BinaryHeap<Reverse<(u128, usize, usize)>>,
    active_neighbors: Vec<Vec<(usize, u128)>>,
    state: Vec<PeelState>,
    merged_weight: Vec<u128>,
    suffix: Vec<usize>,
}

impl MinimumDegreeOrder {
    fn new(node: &[usize], boundary: &[u128], adj: &[FibHashMap<usize, u128>]) -> Self {
        let n = node.len();
        let mut order: Vec<_> = (0..n).filter(|&v| node[v] != usize::MAX).collect();
        let mut removal_degree = vec![0; n];
        let mut residual = vec![0; n];
        for &v in &order {
            residual[v] = boundary[node[v]];
        }
        let mut heap: BinaryHeap<_> = order
            .iter()
            .map(|&v| Reverse((residual[v], node[v], v)))
            .collect();
        let mut position = vec![usize::MAX; n];
        for (i, slot) in order.iter_mut().enumerate() {
            let (d, v) = loop {
                let Reverse((d, _, v)) = heap.pop().unwrap();
                if position[v] == usize::MAX && d == residual[v] {
                    break (d, v);
                }
            };
            removal_degree[v] = d;
            *slot = v;
            position[v] = i;
            for (&u, &w) in &adj[v] {
                if position[u] == usize::MAX {
                    residual[u] -= w;
                    heap.push(Reverse((residual[u], node[u], u)));
                }
            }
        }
        heap.clear();
        Self {
            vertices: order,
            removal_degree,
            position,
            residual,
            heap,
            active_neighbors: vec![Vec::new(); n],
            state: vec![PeelState::Waiting; n],
            merged_weight: vec![0; n],
            suffix: Vec::new(),
        }
    }

    fn push_merged(
        &mut self,
        a: usize,
        internal: u128,
        node: &[usize],
        adj: &[FibHashMap<usize, u128>],
    ) {
        let first = if adj[a].len() < self.vertices.len() / 16 {
            for (&v, &w) in &adj[a] {
                self.merged_weight[v] = w;
            }
            let first = self.first_violation(internal, |v| self.merged_weight[v]);
            for &v in adj[a].keys() {
                self.merged_weight[v] = 0;
            }
            first
        } else {
            self.first_violation(internal, |v| adj[a].get(&v).copied().unwrap_or(0))
        };
        if let Some((i, degree)) = first {
            self.repair(i, a, degree, node, adj);
        } else {
            self.removal_degree[a] = 0;
            self.position[a] = self.vertices.len();
            self.vertices.push(a);
        }
    }

    fn first_violation(
        &self,
        internal: u128,
        weight: impl Fn(usize) -> u128,
    ) -> Option<(usize, u128)> {
        let mut degree = 0;
        let mut first = None;
        for (i, &v) in self.vertices.iter().enumerate().rev() {
            degree += weight(v);
            // The old minimum is at most the mean of the last pair's degrees,
            // i.e. degree / 2 + internal. The merged degree only grows to the left.
            if degree / 2 >= internal {
                break;
            }
            if degree < self.removal_degree[v] {
                first = Some((i, degree));
            }
        }
        first
    }

    fn repair(
        &mut self,
        first: usize,
        a: usize,
        mut d: u128,
        node: &[usize],
        adj: &[FibHashMap<usize, u128>],
    ) {
        self.suffix.clear();
        self.suffix.extend_from_slice(&self.vertices[first..]);
        self.vertices.truncate(first);
        let mut cursor = 0;
        let mut v = a;
        loop {
            let early = self.suffix.get(cursor) != Some(&v);
            self.removal_degree[v] = d;
            self.vertices.push(v);
            self.state[v] = PeelState::Removed;
            for &(u, w) in &self.active_neighbors[v] {
                if self.state[u] != PeelState::Removed {
                    self.residual[u] -= w;
                    self.heap.push(Reverse((self.residual[u], node[u], u)));
                }
            }
            if early {
                // Only neighbors of an early removal can outrank the next vertex in the old order.
                for &u in adj[v].keys() {
                    if self.position[u] < first || self.state[u] != PeelState::Waiting {
                        continue;
                    }
                    self.state[u] = PeelState::Active;
                    let mut residual = 0;
                    for (&x, &w) in &adj[u] {
                        if self.position[x] >= first && self.state[x] != PeelState::Removed {
                            residual += w;
                            self.active_neighbors[x].push((u, w));
                        }
                    }
                    self.residual[u] = residual;
                    self.heap.push(Reverse((residual, node[u], u)));
                }
            }
            while cursor < self.suffix.len()
                && self.state[self.suffix[cursor]] == PeelState::Removed
            {
                cursor += 1;
            }
            let Some(&head) = self.suffix.get(cursor) else {
                break;
            };
            while let Some(&Reverse((k, _, x))) = self.heap.peek() {
                if self.state[x] != PeelState::Removed && self.residual[x] == k {
                    break;
                }
                self.heap.pop();
            }
            let Some(&Reverse(best)) = self.heap.peek() else {
                self.vertices.extend(
                    self.suffix[cursor..]
                        .iter()
                        .copied()
                        .filter(|&u| self.state[u] != PeelState::Removed),
                );
                break;
            };
            let head_key = if self.state[head] == PeelState::Active {
                self.residual[head]
            } else {
                self.removal_degree[head]
            };
            (d, _, v) = best.min((head_key, node[head], head));
        }
        self.heap.clear();
        for (i, &v) in self.vertices[first..].iter().enumerate() {
            self.position[v] = first + i;
            self.active_neighbors[v].clear();
            self.state[v] = PeelState::Waiting;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::{
        Xorshift,
        testutil::{exhaustive_sequences, sequence_cases},
    };

    #[test]
    fn extreme_sets() {
        let mut rng = Xorshift::default();
        for n in 1..=9 {
            let pairs: Vec<_> = (0..n).flat_map(|u| (0..u).map(move |v| (u, v))).collect();
            let len = pairs.len()..=pairs.len();
            let exhaustive = (n <= 4)
                .then(|| exhaustive_sequences(0..=6u64, len.clone()))
                .into_iter()
                .flatten();
            let structured: Vec<_> = sequence_cases(&mut rng, 0..=7u64, len).collect();
            let trials = if n >= 5 { 160 } else { 0 };
            let sampled = (0..trials).map(|trial| {
                (0..pairs.len())
                    .map(|_| rng.rand(12).saturating_sub(trial % 10))
                    .collect()
            });
            for weights in exhaustive.chain(structured).chain(sampled) {
                let edges: Vec<_> = pairs
                    .iter()
                    .zip(weights)
                    .map(|(&(u, v), w)| (u, v, w))
                    .collect();
                let (parent, boundary) =
                    UndirectedEdgeListGraph::from_edges(n, edges.iter().map(|&(u, v, _)| (u, v)))
                        .extreme_set_tree(|i| edges[i].2);
                let mut sets = vec![0usize; boundary.len()];
                for (v, s) in sets.iter_mut().take(n).enumerate() {
                    *s = 1 << v;
                }
                for (v, p) in parent.into_iter().enumerate() {
                    assert!(v < p);
                    sets[p] |= sets[v];
                }
                let cuts: Vec<u128> = (0..1usize << n)
                    .map(|s| {
                        edges
                            .iter()
                            .filter(|&&(u, v, _)| ((s >> u) ^ (s >> v)) & 1 != 0)
                            .map(|e| u128::from(e.2))
                            .sum()
                    })
                    .collect();
                for (&s, d) in sets.iter().zip(boundary) {
                    assert_eq!(d, cuts[s]);
                }
                let mut minimum = cuts.clone();
                minimum[0] = u128::MAX;
                let mut expected = Vec::new();
                for s in 1..cuts.len() {
                    let below = (0..n)
                        .filter(|&v| s >> v & 1 != 0)
                        .map(|v| minimum[s ^ (1 << v)])
                        .min()
                        .unwrap();
                    if cuts[s] < below || s + 1 == cuts.len() {
                        expected.push(s);
                    }
                    minimum[s] = cuts[s].min(below);
                }
                sets.sort_unstable();
                assert_eq!(sets, expected);
            }
        }
        // Naively contract the last pair of a minimum degree order.
        for _ in 0..40 {
            let n = rng.random(33..=128);
            let extra = rng.random(0..=n);
            let edges: Vec<_> = (1..n + extra)
                .map(|v| {
                    let ends = if v < n {
                        (rng.random(0..v), v)
                    } else {
                        (rng.random(0..n), rng.random(0..n))
                    };
                    (ends.0, ends.1, rng.random(0..=8u64))
                })
                .collect();
            let (parent, boundary) =
                UndirectedEdgeListGraph::from_edges(n, edges.iter().map(|&(u, v, _)| (u, v)))
                    .extreme_set_tree(|i| edges[i].2);
            let mut sets: Vec<_> = (0..n).map(|v| 1u128 << v).collect();
            sets.resize(boundary.len(), 0);
            for (v, p) in parent.into_iter().enumerate() {
                assert!(v < p);
                sets[p] |= sets[v];
            }
            let mut found: Vec<_> = sets.into_iter().zip(boundary).collect();
            found.sort_unstable();
            let mut matrix = vec![vec![0; n]; n];
            for (u, v, w) in edges {
                if u != v {
                    matrix[u][v] += u128::from(w);
                    matrix[v][u] += u128::from(w);
                }
            }
            let mut sets: Vec<_> = (0..n).map(|v| 1u128 << v).collect();
            let mut minimum: Vec<u128> = matrix.iter().map(|row| row.iter().sum()).collect();
            let mut expected: Vec<_> = sets.iter().copied().zip(minimum.clone()).collect();
            let mut active: Vec<_> = (0..n).collect();
            while active.len() > 1 {
                let mut degree = vec![0; n];
                for &u in &active {
                    degree[u] = active.iter().map(|&v| matrix[u][v]).sum();
                }
                let mut rest = active.clone();
                while rest.len() > 2 {
                    let i = (0..rest.len()).min_by_key(|&i| degree[rest[i]]).unwrap();
                    let v = rest.swap_remove(i);
                    for &u in &rest {
                        degree[u] -= matrix[u][v];
                    }
                }
                let (a, b) = (rest[0], rest[1]);
                active.retain(|&v| v != b);
                sets[a] |= sets[b];
                for &v in &active {
                    if v != a {
                        matrix[a][v] += matrix[b][v];
                        matrix[v][a] = matrix[a][v];
                    }
                }
                let cut = active
                    .iter()
                    .filter(|&&v| v != a)
                    .map(|&v| matrix[a][v])
                    .sum();
                let below = minimum[a].min(minimum[b]);
                if cut < below || active.len() == 1 {
                    expected.push((sets[a], cut));
                }
                minimum[a] = cut.min(below);
            }
            expected.sort_unstable();
            assert_eq!(found, expected);
        }
    }

    #[test]
    fn global_cut() {
        let mut rng = Xorshift::default();
        assert!(
            UndirectedEdgeListGraph::new(0)
                .global_minimum_cut(|_| unreachable!())
                .is_none()
        );
        assert!(
            UndirectedEdgeListGraph::from_edges(1, [(0, 0)])
                .global_minimum_cut(|_| 1)
                .is_none()
        );
        // Blocks joined by heavy edges leave at most 2^(k - 1) - 1 candidates.
        for trial in 0..3000 {
            let k = rng.random(2..=8);
            let n = match trial % 3 {
                2 if trial % 60 == 2 => 128 + trial / 60 % 2,
                0 => k,
                1 => rng.random(k..=40),
                _ => rng.random(k..=160),
            };
            let block: Vec<_> = (0..n)
                .map(|v| if v < k { v } else { rng.random(0..k) })
                .collect();
            let light = u64::MAX >> rng.random(if n == k { 0..=63 } else { 14..=63 });
            let mut edges: Vec<_> = (k..n).map(|v| (block[v], v, u64::MAX)).collect();
            let m = if rng.gen_bool(0.5) {
                rng.random(0..=2 * n)
            } else {
                rng.random(0..=n * n / 2)
            };
            edges.extend(
                (0..m).map(|_| (rng.random(0..n), rng.random(0..n), rng.random(0..=light))),
            );
            rng.shuffle(&mut edges);
            let mut between = [[0; 8]; 8];
            for &(u, v, w) in &edges {
                between[block[u]][block[v]] += u128::from(w);
            }
            let expected = (1usize..1 << (k - 1))
                .map(|mask| {
                    (0..k)
                        .flat_map(|a| (0..k).map(move |b| (a, b)))
                        .filter(|&(a, b)| (mask >> a ^ mask >> b) & 1 != 0)
                        .map(|(a, b)| between[a][b])
                        .sum()
                })
                .min()
                .unwrap();
            let (value, side) =
                UndirectedEdgeListGraph::from_edges(n, edges.iter().map(|&(u, v, _)| (u, v)))
                    .global_minimum_cut(|i| edges[i].2)
                    .unwrap();
            assert_eq!(value, expected);
            assert_eq!(side.len(), n);
            assert!(side.contains(&false) && side.contains(&true));
            let cut = edges.iter().filter(|e| side[e.0] != side[e.1]);
            assert_eq!(cut.map(|e| u128::from(e.2)).sum::<u128>(), value);
        }
    }
}
