use std::{collections::VecDeque, mem::swap};

#[derive(Debug, Clone)]
pub struct GeneralMatching {
    size: usize,
    edges: Vec<(u32, u32)>,
    mate: Vec<u32>,
    matching_size: usize,
    status: Status,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
enum Status {
    Dirty,
    Maximum,
    AtActiveBound,
}

impl GeneralMatching {
    pub fn new(size: usize) -> Self {
        Self {
            size,
            edges: Vec::new(),
            mate: Vec::new(),
            matching_size: 0,
            status: Status::Maximum,
        }
    }
    pub fn add_edge(&mut self, u: usize, v: usize) {
        assert!(u < self.size && v < self.size);
        if u != v && self.matching_size < self.size / 2 {
            self.edges.push((u as u32, v as u32));
            // Both endpoints were already counted in the non-isolated vertex bound.
            if self.status == Status::AtActiveBound
                && self.mate[u] < self.size as u32
                && self.mate[v] < self.size as u32
            {
                return;
            }
            self.status = Status::Dirty;
        }
    }
    pub fn from_edges(size: usize, edges: &[(usize, usize)]) -> Self {
        let mut this = Self::new(size);
        (this.mate, this.matching_size) = Self::initial_matching(size, edges.iter().copied());
        if this.matching_size != 0 && this.matching_size < size / 2 {
            this.edges.extend(
                edges
                    .iter()
                    .filter(|&&(u, v)| u != v)
                    .map(|&(u, v)| (u as u32, v as u32)),
            );
            this.status = Status::Dirty;
        }
        this
    }
    pub fn maximum_matching(&mut self) -> Vec<(usize, usize)> {
        if self.status == Status::Dirty {
            let edges = self.edges.iter().map(|&(u, v)| (u as usize, v as usize));
            if self.matching_size == 0 {
                (self.mate, self.matching_size) = Self::initial_matching(self.size, edges);
            }
            if self.matching_size < self.size / 2 {
                let (count, upper) =
                    Self::complete(&mut self.mate, self.matching_size, &self.edges);
                self.matching_size = count;
                self.status = if count == upper {
                    Status::AtActiveBound
                } else {
                    Status::Maximum
                };
            } else {
                self.status = Status::Maximum;
            }
            if self.matching_size == self.size / 2 {
                self.edges = Vec::new();
            }
        }
        let mut pairs = Vec::with_capacity(self.matching_size);
        pairs.extend(self.mate.iter().enumerate().filter_map(|(u, &v)| {
            let v = v as usize;
            (u < v && v < self.size).then_some((u, v))
        }));
        pairs
    }

    fn initial_matching<I>(size: usize, edges: I) -> (Vec<u32>, usize)
    where
        I: DoubleEndedIterator<Item = (usize, usize)>,
    {
        let free = size as u32;
        let mut mate = vec![free; size];
        let mut count = 0;
        for (u, v) in edges.rev() {
            assert!(u < size && v < size);
            if u != v && mate[u] == free && mate[v] == free {
                mate[u] = v as u32;
                mate[v] = u as u32;
                count += 1;
            }
        }
        (mate, count)
    }

    fn complete(mate: &mut [u32], mut count: usize, stored_edges: &[(u32, u32)]) -> (usize, usize) {
        let edges = stored_edges.iter().map(|&(u, v)| (u as usize, v as usize));
        let size = mate.len();
        let mut degree = vec![0; size];
        let mut neighbors_xor = vec![0; size];
        for (u, v) in edges.clone() {
            degree[u] += 1;
            degree[v] += 1;
            neighbors_xor[u] ^= v;
            neighbors_xor[v] ^= u;
        }
        let active_vertices = degree.iter().filter(|&&d| d != 0).count();
        let upper = active_vertices / 2;
        if count == upper {
            return (count, upper);
        }
        if active_vertices < size - size / 4 {
            return Self::complete_compact(mate, count, stored_edges, degree, active_vertices);
        }
        for root in 0..size {
            let mut u = root;
            while degree[u] == 1 {
                let v = neighbors_xor[u];
                if mate[u] == size as u32 {
                    let old = mate[v] as usize;
                    // A partner already peeled from the graph fixes this matching edge.
                    if old == size || degree[old] != 0 {
                        if old == size {
                            count += 1;
                        } else {
                            mate[old] = size as u32;
                        }
                        mate[u] = v as u32;
                        mate[v] = u as u32;
                    }
                }
                degree[u] = 0;
                degree[v] -= 1;
                neighbors_xor[v] ^= u;
                u = v;
            }
        }
        let mut free = (0..size)
            .filter(|&v| mate[v] == size as u32 && degree[v] != 0)
            .count();
        if free < 2 {
            return (count, upper);
        }
        for (u, v) in edges.clone().rev() {
            if mate[u] == size as u32 && mate[v] == size as u32 {
                mate[u] = v as u32;
                mate[v] = u as u32;
                count += 1;
                free -= 2;
                if free < 2 {
                    return (count, upper);
                }
            }
        }
        if Self::certifies_maximum(mate, &degree, edges.clone()) {
            return (count, upper);
        }

        let mut active: Vec<_> = (0..size)
            .map(|v| degree[v] != 0 && (mate[v] == size as u32 || degree[mate[v] as usize] != 0))
            .collect();
        if edges.len() > size.saturating_mul(16) {
            Self::freeze_certified_components(mate, edges.clone(), &mut active);
        }
        let mut start = degree;
        start.push(0);
        if active.iter().zip(&start).any(|(&a, &d)| !a && d != 0) {
            start.fill(0);
            for (u, v) in edges.clone() {
                if active[u] && active[v] {
                    start[u] += 1;
                    start[v] += 1;
                }
            }
        }
        let has_leaf = start.contains(&1);
        for v in 0..size {
            start[v + 1] += start[v];
        }
        let mut adj = vec![0u32; start[size]];
        for (u, v) in edges.rev() {
            if active[u] && active[v] {
                start[u] -= 1;
                adj[start[u]] = v as u32;
                start[v] -= 1;
                adj[start[v]] = u as u32;
            }
        }
        if has_leaf && adj.len() <= size.saturating_mul(12) {
            count = Self::peel_leaves(mate, count, &mut start, &mut adj);
        }
        let mut search = Search {
            size,
            start: &start,
            adj: &adj,
            mate,
            matching_size: count,
            parent: vec![size as u32; size + 1],
            base: vec![size as u32; size + 1],
            state: vec![Search::UNSEEN; size],
            tree: vec![size as u32; size],
            seen: vec![0; size],
            queue: VecDeque::new(),
            timestamp: 0,
        };
        search.compute(upper);
        (search.matching_size, upper)
    }

    fn complete_compact(
        mate: &mut [u32],
        count: usize,
        edges: &[(u32, u32)],
        mut positions: Vec<usize>,
        active_vertices: usize,
    ) -> (usize, usize) {
        let size = mate.len();
        let mut vertices = Vec::with_capacity(active_vertices);
        for (v, position) in positions.iter_mut().enumerate() {
            if *position != 0 {
                *position = vertices.len();
                vertices.push(v);
            }
        }
        let mut compact_mate: Vec<_> = vertices
            .iter()
            .map(|&v| {
                let w = mate[v] as usize;
                if w == size {
                    active_vertices as u32
                } else {
                    positions[w] as u32
                }
            })
            .collect();
        let compact_edges: Vec<_> = edges
            .iter()
            .map(|&(u, v)| (positions[u as usize] as u32, positions[v as usize] as u32))
            .collect();
        let result = Self::complete(&mut compact_mate, count, &compact_edges);
        for (&v, w) in vertices.iter().zip(compact_mate) {
            mate[v] = if w as usize == active_vertices {
                size as u32
            } else {
                vertices[w as usize] as u32
            };
        }
        result
    }

    fn peel_leaves(
        mate: &mut [u32],
        mut count: usize,
        start: &mut [usize],
        adj: &mut Vec<u32>,
    ) -> usize {
        let size = mate.len();
        let mut degree: Vec<_> = start.windows(2).map(|p| p[1] - p[0]).collect();
        let mut leaves: Vec<_> = (0..size).filter(|&v| degree[v] == 1).collect();
        while let Some(u) = leaves.pop() {
            if degree[u] != 1 {
                continue;
            }
            let v = adj[start[u]..start[u + 1]]
                .iter()
                .map(|&v| v as usize)
                .find(|&v| degree[v] != 0)
                .unwrap();
            // A maximum matching can pair a free leaf with its only neighbor.
            if mate[u] == size as u32 {
                let old = mate[v] as usize;
                if old == size {
                    count += 1;
                } else {
                    mate[old] = size as u32;
                }
                mate[u] = v as u32;
                mate[v] = u as u32;
            }
            degree[u] = 0;
            degree[v] = 0;
            for &x in &adj[start[v]..start[v + 1]] {
                let d = &mut degree[x as usize];
                if *d != 0 {
                    *d -= 1;
                    if *d == 1 {
                        leaves.push(x as usize);
                    }
                }
            }
        }
        let mut write = 0;
        for u in 0..size {
            let from = start[u];
            start[u] = write;
            if degree[u] != 0 {
                for read in from..start[u + 1] {
                    let v = adj[read];
                    if degree[v as usize] != 0 {
                        adj[write] = v;
                        write += 1;
                    }
                }
            }
        }
        adj.truncate(write);
        start[size] = write;
        count
    }

    fn freeze_certified_components(
        mate: &[u32],
        edges: impl Iterator<Item = (usize, usize)>,
        active: &mut [bool],
    ) {
        let size = mate.len();
        let mut base: Vec<_> = (0..size as u32).collect();
        let mut exposed: Vec<_> = mate.iter().map(|&v| u8::from(v == size as u32)).collect();
        for (u, v) in edges {
            if base[u] != base[v] && active[u] && active[v] {
                let u = find(&mut base, u);
                let v = find(&mut base, v);
                if u != v {
                    base[u] = v as u32;
                    exposed[v] = (exposed[u] + exposed[v]).min(2);
                }
            }
        }
        for (u, keep) in active.iter_mut().enumerate() {
            // A component with at most one exposed vertex meets its own upper bound.
            *keep &= exposed[find(&mut base, u)] >= 2;
        }
    }

    fn certifies_maximum(
        mate: &[u32],
        degree: &[usize],
        edges: impl Iterator<Item = (usize, usize)>,
    ) -> bool {
        use std::cmp::Ordering::{Greater, Less};

        let size = mate.len();
        // Deleting the higher-degree end of each unequal pair removes one matched edge
        // per deleted vertex. The bound is tight if each remaining component has at most
        // one exposed vertex.
        let role: Vec<_> = (0..size)
            .map(|v| {
                if mate[v] == size as u32 {
                    Less
                } else {
                    degree[v].cmp(&degree[mate[v] as usize])
                }
            })
            .collect();
        let mut base: Vec<_> = (0..size as u32).collect();
        for (u, v) in edges {
            if role[u] == Greater || role[v] == Greater || base[u] == base[v] {
                continue;
            }
            let u = find(&mut base, u);
            let v = find(&mut base, v);
            if u == v {
                continue;
            }
            // A component's root is exposed in the remaining matching if any vertex is.
            match (role[u], role[v]) {
                (Less, Less) => return false,
                (_, Less) => base[u] = v as u32,
                _ => base[v] = u as u32,
            }
        }
        true
    }
}

fn find(base: &mut [u32], mut v: usize) -> usize {
    while base[v] as usize != v {
        let parent = base[v] as usize;
        base[v] = base[parent];
        v = base[v] as usize;
    }
    v
}

struct Search<'a> {
    size: usize,
    start: &'a [usize],
    adj: &'a [u32],
    mate: &'a mut [u32],
    matching_size: usize,
    parent: Vec<u32>,
    base: Vec<u32>,
    state: Vec<u8>,
    tree: Vec<u32>,
    seen: Vec<usize>,
    queue: VecDeque<(usize, usize)>,
    timestamp: usize,
}
impl Search<'_> {
    fn compute(&mut self, upper: usize) {
        for u in 0..self.size {
            if self.mate[u] != self.size as u32 {
                continue;
            }
            if let Some(&v) = self.adj[self.start[u]..self.start[u + 1]]
                .iter()
                .find(|&&v| self.mate[v as usize] == self.size as u32)
            {
                let v = v as usize;
                self.mate[u] = v as u32;
                self.mate[v] = u as u32;
                self.matching_size += 1;
            } else if let Some((&v, rest)) =
                self.adj[self.start[u]..self.start[u + 1]].split_first()
                && rest.iter().all(|&w| w == v)
            {
                let v = v as usize;
                let old = self.mate[v] as usize;
                self.mate[old] = self.size as u32;
                self.mate[v] = u as u32;
                self.mate[u] = v as u32;
            }
        }
        let mut roots: Vec<_> = (0..self.size)
            .filter(|&v| self.mate[v] == self.size as u32 && self.start[v] != self.start[v + 1])
            .collect();
        if roots.len() >= 64 && self.adj.len() / 4 <= upper {
            let mut seen = vec![false; self.size];
            let mut vertices = Vec::new();
            let mut component_roots = Vec::new();
            for root in roots {
                if seen[root] {
                    continue;
                }
                vertices.clear();
                vertices.push(root);
                seen[root] = true;
                let mut head = 0;
                while head < vertices.len() {
                    let u = vertices[head];
                    head += 1;
                    for &v in &self.adj[self.start[u]..self.start[u + 1]] {
                        let v = v as usize;
                        if !seen[v] {
                            seen[v] = true;
                            vertices.push(v);
                        }
                    }
                }
                component_roots.clear();
                component_roots.extend(
                    vertices
                        .iter()
                        .copied()
                        .filter(|&v| self.mate[v] == self.size as u32),
                );
                self.augment_roots(&mut component_roots, Some(&vertices));
            }
        } else {
            self.augment_roots(&mut roots, None);
        }
    }

    fn augment_roots(&mut self, roots: &mut Vec<usize>, component: Option<&[usize]>) {
        while roots.len() >= 2 {
            let before = self.matching_size;
            self.augment_forest(roots);
            if self.matching_size == before {
                break;
            }
            roots.retain(|&v| self.mate[v] == self.size as u32);
            if let Some(vertices) = component {
                for &v in vertices {
                    self.state[v] = Self::UNSEEN;
                }
            } else {
                self.state.fill(Self::UNSEEN);
            }
        }
    }

    const UNSEEN: u8 = 0;
    const OUTER: u8 = 1;
    const INNER: u8 = 2;

    fn lca(&mut self, mut u: usize, mut v: usize) -> usize {
        self.timestamp += 1;
        u = find(&mut self.base, u);
        v = find(&mut self.base, v);
        loop {
            if u != self.size {
                if self.seen[u] == self.timestamp {
                    return u;
                }
                self.seen[u] = self.timestamp;
                u = find(&mut self.base, self.parent[self.mate[u] as usize] as usize);
            }
            swap(&mut u, &mut v);
        }
    }

    fn contract(&mut self, mut v: usize, mut child: usize, ancestor: usize, root: u32) {
        while find(&mut self.base, v) != ancestor {
            self.parent[v] = child as u32;
            child = self.mate[v] as usize;
            if self.state[child] == Self::INNER {
                self.state[child] = Self::OUTER;
                self.tree[child] = root;
                self.queue.push_back((child, self.start[child]));
            }
            if self.base[v] as usize == v {
                self.base[v] = ancestor as u32;
            }
            if self.base[child] as usize == child {
                self.base[child] = ancestor as u32;
            }
            v = self.parent[child] as usize;
        }
    }

    fn augment(&mut self, u: usize, v: usize) {
        let stems = [self.mate[u] as usize, self.mate[v] as usize];
        self.mate[u] = v as u32;
        self.mate[v] = u as u32;
        for mut v in stems {
            while v != self.size {
                let u = self.parent[v] as usize;
                let next = self.mate[u] as usize;
                self.mate[u] = v as u32;
                self.mate[v] = u as u32;
                v = next;
            }
        }
    }

    fn augment_forest(&mut self, roots: &[usize]) {
        self.queue.clear();
        for &root in roots {
            self.state[root] = Self::OUTER;
            self.base[root] = root as u32;
            self.tree[root] = root as u32;
            self.queue.push_back((root, self.start[root]));
        }
        let mut remaining = roots.len();
        let mut scanned = 0;
        while let Some((u, start)) = self.queue.pop_front() {
            let root = self.tree[u];
            // A used tree is frozen for this phase. Its new matching stays within
            // the two trees joined by the augmentation.
            if self.mate[root as usize] != self.size as u32 {
                continue;
            }
            let end = self.start[u + 1];
            let mut edge = start;
            while edge < end {
                let v = self.adj[edge] as usize;
                edge += 1;
                if self.state[v] == Self::UNSEEN {
                    self.parent[v] = u as u32;
                    self.state[v] = Self::INNER;
                    self.base[v] = v as u32;
                    let w = self.mate[v] as usize;
                    self.state[w] = Self::OUTER;
                    self.base[w] = w as u32;
                    self.tree[w] = root;
                    self.queue.push_back((w, self.start[w]));
                    if edge < end {
                        // Give the other trees a turn before growing another branch.
                        self.queue.push_back((u, edge));
                    }
                    break;
                } else if self.state[v] == Self::OUTER {
                    let other = self.tree[v];
                    if other != root {
                        if self.mate[other as usize] != self.size as u32 {
                            // A restart can revisit the frozen trees with the new matching.
                            if remaining != roots.len()
                                && scanned + (edge - start) <= self.adj.len() / 256
                            {
                                return;
                            }
                            continue;
                        }
                        self.augment(u, v);
                        self.matching_size += 1;
                        remaining -= 2;
                        if remaining < 2 {
                            return;
                        }
                        break;
                    }
                    if self.base[u] != self.base[v]
                        && find(&mut self.base, u) != find(&mut self.base, v)
                    {
                        let ancestor = self.lca(u, v);
                        self.contract(u, v, ancestor, root);
                        self.contract(v, u, ancestor, root);
                    }
                }
            }
            scanned += edge - start;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        rand,
        tools::{Xorshift, testutil::exhaustive_sequences},
    };

    fn brute_maximum_matching(n: usize, edges: &[(usize, usize)]) -> usize {
        let mut adj = vec![vec![false; n]; n];
        for &(u, v) in edges {
            adj[u][v] = true;
            adj[v][u] = true;
        }
        let mut dp = vec![0usize; 1 << n];
        for mask in 1usize..1 << n {
            let i = mask.trailing_zeros() as usize;
            let mask_without_i = mask & !(1 << i);
            let mut best = dp[mask_without_i];
            let mut m = mask_without_i;
            while m != 0 {
                let j = m.trailing_zeros() as usize;
                if adj[i][j] {
                    let val = 1 + dp[mask_without_i & !(1 << j)];
                    if val > best {
                        best = val;
                    }
                }
                m &= m - 1;
            }
            dp[mask] = best;
        }
        dp[(1 << n) - 1]
    }

    #[test]
    fn test_general_matching() {
        const Q: usize = 200;
        const N: usize = 10;
        let mut rng = Xorshift::default();
        for _ in 0..Q {
            rand!(rng, n: 1..=N, sparsity: 1..=3usize);
            let mut edges = vec![];
            for i in 0..n {
                for j in i + 1..n {
                    rand!(rng, b: 0..sparsity);
                    if b == 0 {
                        edges.push((i, j));
                    }
                }
            }
            rand!(rng, split: 0..=edges.len());
            let mut gm = GeneralMatching::from_edges(n, &edges[..split]);
            assert_eq!(
                gm.maximum_matching().len(),
                brute_maximum_matching(n, &edges[..split])
            );
            for &(u, v) in &edges[split..] {
                gm.add_edge(u, v);
            }
            let matching = gm.maximum_matching();
            let mut used = vec![false; n];
            let mut adj = vec![vec![false; n]; n];
            for &(u, v) in &edges {
                adj[u][v] = true;
                adj[v][u] = true;
            }
            for &(u, v) in &matching {
                assert!(u < v);
                assert!(adj[u][v]);
                assert!(!used[u]);
                assert!(!used[v]);
                used[u] = true;
                used[v] = true;
            }
            assert_eq!(matching.len(), brute_maximum_matching(n, &edges));
        }
    }

    #[test]
    fn small_graphs() {
        for n in 0..=6 {
            let pairs: Vec<_> = (0..n).flat_map(|v| (0..v).map(move |u| (u, v))).collect();
            for present in exhaustive_sequences([false, true], pairs.len()..=pairs.len()) {
                let edges: Vec<_> = pairs
                    .iter()
                    .copied()
                    .zip(present)
                    .filter_map(|(e, p)| p.then_some(e))
                    .collect();
                let mut g = GeneralMatching::from_edges(n, &edges);
                for v in 0..n {
                    g.add_edge(v, v);
                }
                for &(u, v) in &edges {
                    g.add_edge(u, v);
                }
                assert_eq!(
                    g.maximum_matching().len(),
                    brute_maximum_matching(n, &edges)
                );
            }
        }
    }

    #[test]
    fn disjoint_cycles() {
        let mut rng = Xorshift::default();
        for lengths in exhaustive_sequences(3..=18, 1..=4) {
            let n = lengths.iter().sum();
            let mut edges = Vec::with_capacity(n);
            let mut start = 0;
            for &len in &lengths {
                edges.extend((start + 1..start + len).map(|v| (v - 1, v)));
                edges.push((start, start + len - 1));
                start += len;
            }
            rng.shuffle(&mut edges);
            let pairs = GeneralMatching::from_edges(n, &edges).maximum_matching();
            assert_eq!(pairs.len(), lengths.iter().map(|len| len / 2).sum());
            let mut used = vec![false; n];
            for (u, v) in pairs {
                assert!(edges.contains(&(u, v)) && !used[u] && !used[v]);
                used[u] = true;
                used[v] = true;
            }
        }
    }

    #[test]
    fn matching_across_search_phases() {
        let mut edges = Vec::new();
        let mut matched = Vec::new();
        let mut v = 4;
        for (start, end) in [(0, 1), (0, 3), (2, 1)] {
            for _ in 0..2 {
                edges.extend([(start, v), (v + 1, v + 2), (v + 3, v + 4), (v + 5, end)]);
                matched.extend([(v, v + 1), (v + 2, v + 3), (v + 4, v + 5)]);
                v += 6;
            }
        }
        edges.extend(matched);
        // The free vertices of the triangles and two edges removed as leaves let the search
        // run per component.
        let size = v + 3 * 64 + 4;
        for u in (v..size - 4).step_by(3) {
            edges.extend([(u, u + 1), (u + 1, u + 2), (u + 2, u)]);
        }
        edges.extend([(size - 4, size - 3), (size - 2, size - 1)]);
        let pairs = GeneralMatching::from_edges(size, &edges).maximum_matching();
        assert_eq!(pairs.len(), v / 2 + 64 + 2);
    }
}
