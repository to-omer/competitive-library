use std::{collections::VecDeque, ops::Range};

#[derive(Debug, Clone)]
pub struct BipartiteMatching {
    left_size: usize,
    edges: Vec<(u32, u32)>,
    mate: Vec<u32>,
    graph: Option<Adjacency>,
}

impl BipartiteMatching {
    pub fn new(left_size: usize, right_size: usize) -> Self {
        Self {
            left_size,
            edges: Vec::new(),
            mate: vec![!0; left_size + right_size],
            graph: None,
        }
    }
    pub fn add_edge(&mut self, l: usize, r: usize) {
        assert!(l < self.left_size && r < self.mate.len() - self.left_size);
        self.edges.push((l as u32, (self.left_size + r) as u32));
        self.graph = None;
    }
    pub fn from_edges(left_size: usize, right_size: usize, lr: &[(usize, usize)]) -> Self {
        let mut bm = Self::new(left_size, right_size);
        bm.edges.reserve(lr.len());
        for &(l, r) in lr {
            bm.add_edge(l, r);
        }
        bm
    }
    pub fn maximum_matching(&mut self) -> Vec<(usize, usize)> {
        self.solve();
        let mut res = Vec::with_capacity(self.left_size.min(self.mate.len() - self.left_size));
        for (l, &r) in self.mate[..self.left_size].iter().enumerate() {
            if r != !0 {
                res.push((l, r as usize - self.left_size));
            }
        }
        res
    }
    pub fn minimum_edge_cover(&mut self) -> Vec<(usize, usize)> {
        let mut cover = self.maximum_matching();
        let graph = self.graph.as_ref().unwrap();
        for (v, &partner) in self.mate.iter().enumerate() {
            if partner == !0
                && let Some(&u) = graph.row(v).first()
            {
                let u = u as usize;
                cover.push((v.min(u), v.max(u) - self.left_size));
            }
        }
        cover
    }
    pub fn minimum_vertex_cover(&mut self) -> (Vec<usize>, Vec<usize>) {
        self.vertex_set(false)
    }
    pub fn maximum_independent_set(&mut self) -> (Vec<usize>, Vec<usize>) {
        self.vertex_set(true)
    }
    fn vertex_set(&mut self, independent: bool) -> (Vec<usize>, Vec<usize>) {
        self.solve();
        let mut seen = vec![false; self.mate.len()];
        let mut queue = Vec::new();
        for (l, &r) in self.mate[..self.left_size].iter().enumerate() {
            if r == !0 {
                seen[l] = true;
                queue.push(l);
            }
        }
        let mut i = 0;
        let graph = self.graph.as_ref().unwrap();
        while i < queue.len() {
            let l = queue[i];
            i += 1;
            for &r in graph.row(l) {
                let r = r as usize;
                if !seen[r] {
                    seen[r] = true;
                    let next = self.mate[r] as usize;
                    seen[next] = true;
                    queue.push(next);
                }
            }
        }
        let select = |used: &[bool], value| {
            used.iter()
                .enumerate()
                .filter_map(|(v, &b)| (b == value).then_some(v))
                .collect()
        };
        let (left, right) = seen.split_at(self.left_size);
        (select(left, independent), select(right, !independent))
    }
    fn solve(&mut self) {
        if self.graph.is_some() {
            return;
        }
        let graph = Adjacency::new(self.mate.len(), &self.edges);
        let n = self.left_size;
        let twos = |offsets: &[u32]| offsets.windows(2).filter(|w| w[1] - w[0] == 2).count();
        let left_twos = twos(&graph.start[..=n]);
        let right_twos = twos(&graph.start[n..]);
        let mut left = 0..n;
        let mut right = n..self.mate.len();
        if left_twos > right_twos {
            std::mem::swap(&mut left, &mut right);
        }
        if left_twos.max(right_twos) * 9 < self.edges.len() || self.mate.iter().any(|&v| v != !0) {
            graph.complete(left, right, &mut self.mate);
        } else {
            graph.contract(left, right, &mut self.mate);
        }
        self.graph = Some(graph);
    }
}

#[derive(Debug, Clone)]
struct Adjacency {
    start: Vec<u32>,
    to: Vec<u32>,
}
impl Adjacency {
    fn new(size: usize, edges: &[(u32, u32)]) -> Self {
        let mut start = vec![0; size + 1];
        for &(l, r) in edges {
            start[l as usize] += 1;
            start[r as usize] += 1;
        }
        for i in 0..size {
            start[i + 1] += start[i];
        }
        let mut to = vec![0; 2 * edges.len()];
        for &(l, r) in edges {
            start[l as usize] -= 1;
            to[start[l as usize] as usize] = r;
            start[r as usize] -= 1;
            to[start[r as usize] as usize] = l;
        }
        Self { start, to }
    }
    fn row(&self, v: usize) -> &[u32] {
        &self.to[self.start[v] as usize..self.start[v + 1] as usize]
    }
    fn contract(&self, vertices: Range<usize>, edges: Range<usize>, mate: &mut [u32]) {
        // A degree-two vertex joins its two neighbors. Each tree can match
        // all its edges internally, leaving one vertex for an external match.
        let mut component = vec![!0; mate.len()];
        let mut queue = Vec::with_capacity(vertices.len());
        let mut count = 0u32;
        for root in vertices {
            if component[root] != !0 || self.row(root).is_empty() {
                continue;
            }
            component[root] = count;
            queue.clear();
            queue.push(root);
            let mut i = 0;
            while i < queue.len() {
                let u = queue[i];
                i += 1;
                for &v in self.row(u) {
                    if let &[a, b] = self.row(v as usize) {
                        let w = (a ^ b ^ u as u32) as usize;
                        if component[w] == !0 {
                            component[w] = count;
                            mate[w] = v;
                            mate[v as usize] = w as u32;
                            queue.push(w);
                        }
                    }
                }
            }
            count += 1;
        }
        let mut kept = Vec::with_capacity(edges.len());
        let mut reduced = Vec::with_capacity(self.to.len() / 2);
        for v in edges {
            if mate[v] != !0 || self.row(v).is_empty() {
                continue;
            }
            let id = count + kept.len() as u32;
            for &u in self.row(v) {
                reduced.push((component[u as usize], id));
            }
            kept.push(v);
        }
        let n = count as usize;
        let mut matched = vec![!0; n + kept.len()];
        Self::new(matched.len(), &reduced).complete(0..n, n..matched.len(), &mut matched);
        for (v, &id) in kept.into_iter().zip(&matched[n..]) {
            if id == !0 {
                continue;
            }
            let mut u = *self
                .row(v)
                .iter()
                .find(|&&u| component[u as usize] == id)
                .unwrap();
            let mut w = v as u32;
            loop {
                mate[w as usize] = u;
                std::mem::swap(&mut mate[u as usize], &mut w);
                if w == !0 {
                    break;
                }
                let row = self.row(w as usize);
                u ^= row[0] ^ row[1];
            }
        }
    }
    fn complete(&self, left: Range<usize>, right: Range<usize>, mate: &mut [u32]) {
        let mut degree: Vec<_> = self.start.windows(2).map(|w| w[1] - w[0]).collect();
        for (v, &u) in mate.iter().enumerate() {
            if u != !0 {
                for &w in self.row(v) {
                    degree[w as usize] -= 1;
                }
            }
        }
        let mut queue = Vec::with_capacity(left.len());
        for (v, &d) in degree.iter().enumerate() {
            if d == 1 {
                queue.push(v);
            }
        }
        while let Some(v) = queue.pop() {
            if mate[v] != !0 {
                continue;
            }
            let Some(&u) = self.row(v).iter().find(|&&w| mate[w as usize] == !0) else {
                continue;
            };
            let u = u as usize;
            mate[v] = u as u32;
            mate[u] = v as u32;
            // Only u can have other free neighbors, since v was a leaf.
            for &w in self.row(u) {
                let w = w as usize;
                degree[w] -= 1;
                if degree[w] == 1 {
                    queue.push(w);
                }
            }
        }
        for l in left.clone() {
            if mate[l] == !0
                && let Some(&r) = self.row(l).iter().find(|&&r| mate[r as usize] == !0)
            {
                mate[l] = r;
                mate[r as usize] = l as u32;
            }
        }
        // Lower bounds on alternating distances from free left vertices, in pairs of edges.
        let mut dist = degree;
        let mut free: VecDeque<_> = right
            .filter(|&v| mate[v] == !0 && !self.row(v).is_empty())
            .collect();
        queue.extend(left.filter(|&v| mate[v] == !0 && !self.row(v).is_empty()));
        let mut roots = queue.len();
        let budget = self.to.len() / 4;
        let mut work = budget;
        while let Some(v) = free.pop_front() {
            if work >= budget {
                work = 0;
                // A matched left vertex never becomes free during reassignment.
                queue.truncate(roots);
                queue.retain(|&u| mate[u] == !0);
                roots = queue.len();
                if queue.is_empty() {
                    break;
                }
                dist.fill(!0);
                for &u in &queue {
                    dist[u] = 0;
                }
                let mut i = 0;
                while i < queue.len() {
                    let u = queue[i];
                    i += 1;
                    for &w in self.row(u) {
                        let z = mate[w as usize];
                        if z != !0 && dist[z as usize] == !0 {
                            dist[z as usize] = dist[u] + 1;
                            queue.push(z as usize);
                        }
                    }
                }
            }
            work += self.row(v).len();
            let mut best = u32::MAX;
            let mut next = u32::MAX;
            let mut selected = None;
            for &w in self.row(v) {
                let d = dist[w as usize];
                if d < best {
                    next = best;
                    best = d;
                    selected = Some(w as usize);
                } else {
                    next = next.min(d);
                }
            }
            let Some(u) = selected else {
                continue;
            };
            let old = mate[u];
            if old != !0 {
                mate[old as usize] = !0;
                free.push_back(old as usize);
            }
            mate[u] = v as u32;
            mate[v] = u as u32;
            // A path to the new mate must enter v via a different neighbor.
            dist[u] = next.saturating_add(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        chmax, chmin,
        data_structure::UnionFind,
        rand,
        tools::{Xorshift, testutil::exhaustive_sequences},
    };

    fn gen_graph(n: usize, m: usize, rng: &mut Xorshift) -> Vec<(usize, usize)> {
        let mut uf = UnionFind::new(n + m);
        let mut lr = vec![];
        while uf.size(0) < n + m {
            rand!(rng, l: 0..n, r: 0..m);
            uf.unite(l, r + n);
            lr.push((l, r));
        }
        lr.sort_unstable();
        lr.dedup();
        lr
    }

    fn matchers(n: usize, m: usize, lr: &[(usize, usize)]) -> [BipartiteMatching; 2] {
        let mut incremental = BipartiteMatching::new(n, m);
        let (before, after) = lr.split_at(lr.len() / 2);
        for &(l, r) in before {
            incremental.add_edge(l, r);
        }
        incremental.maximum_matching();
        for &(l, r) in after {
            incremental.add_edge(l, r);
        }
        [BipartiteMatching::from_edges(n, m, lr), incremental]
    }

    const Q: usize = 100;
    const N: usize = 8;
    const M: usize = 8;

    #[test]
    fn test_maximum_matching() {
        let check = |n: usize, m: usize, lr: &[(usize, usize)]| {
            let mut reachable = vec![false; 1 << m];
            reachable[0] = true;
            for l in 0..n {
                let mut next = reachable.clone();
                for (bits, &can_match) in reachable.iter().enumerate() {
                    if can_match {
                        for &(_, r) in lr.iter().filter(|&&(left, _)| left == l) {
                            next[bits | 1 << r] = true;
                        }
                    }
                }
                reachable = next;
            }
            let expected = reachable
                .iter()
                .enumerate()
                .filter_map(|(bits, &reachable)| reachable.then_some(bits.count_ones() as usize))
                .max()
                .unwrap();
            for mut bm in matchers(n, m, lr) {
                let matching = bm.maximum_matching();
                assert_eq!(matching.len(), expected);
                let mut left_used = vec![false; n];
                let mut right_used = vec![false; m];
                for (l, r) in matching {
                    assert!(lr.contains(&(l, r)));
                    assert!(!left_used[l]);
                    assert!(!right_used[r]);
                    left_used[l] = true;
                    right_used[r] = true;
                }
            }
        };
        for n in 0..=4 {
            for m in 0..=4 {
                for mask in exhaustive_sequences([false, true], n * m..=n * m) {
                    let edges: Vec<_> = mask
                        .iter()
                        .enumerate()
                        .filter(|&(_, &b)| b)
                        .map(|(i, _)| (i / m, i % m))
                        .collect();
                    check(n, m, &edges);
                }
            }
        }
        let mut rng = Xorshift::default();
        for _ in 0..Q {
            rand!(rng, n: 0..=N, m: 0..=M);
            let mut lr = vec![];
            for l in 0..n {
                for r in 0..m {
                    if rng.rand(3) == 0 {
                        lr.push((l, r));
                    }
                }
            }
            lr.extend_from_within(..lr.len() / 2);
            rng.shuffle(&mut lr);
            check(n, m, &lr);
        }
    }

    #[test]
    fn test_minimum_edge_cover() {
        let mut rng = Xorshift::default();
        for _ in 0..Q {
            rand!(rng, n: 4..=N, m: 4..=M);
            let lr = gen_graph(n, m, &mut rng);
            let mut dp = vec![vec![!0usize; 1 << m]; 1 << n];
            dp[0][0] = 0;
            for bitl in 0usize..1 << n {
                for bitr in 0usize..1 << m {
                    if dp[bitl][bitr] == !0 {
                        continue;
                    }
                    for &(l, r) in &lr {
                        chmin!(dp[bitl | (1 << l)][bitr | (1 << r)], dp[bitl][bitr] + 1);
                    }
                }
            }
            for mut bm in matchers(n, m, &lr) {
                let cover = bm.minimum_edge_cover();
                assert_eq!(*dp.last().unwrap().last().unwrap(), cover.len());
                let mut left_used = vec![false; n];
                let mut right_used = vec![false; m];
                for (l, r) in cover {
                    assert!(lr.contains(&(l, r)));
                    left_used[l] = true;
                    right_used[r] = true;
                }
                assert!(left_used.iter().all(|&b| b));
                assert!(right_used.iter().all(|&b| b));
            }
        }
    }

    #[test]
    fn test_minimum_vertex_cover() {
        let mut rng = Xorshift::default();
        for _ in 0..Q {
            rand!(rng, n: 4..=N, m: 4..=M);
            let lr = gen_graph(n, m, &mut rng);
            let mut ans = !0usize;
            for bitl in 0usize..1 << n {
                for bitr in 0usize..1 << m {
                    if lr
                        .iter()
                        .all(|&(l, r)| bitl & (1 << l) != 0 || bitr & (1 << r) != 0)
                    {
                        chmin!(ans, (bitl.count_ones() + bitr.count_ones()) as usize);
                    }
                }
            }
            for mut bm in matchers(n, m, &lr) {
                let set = bm.minimum_vertex_cover();
                assert_eq!(ans, set.0.len() + set.1.len());
                for &(l, r) in &lr {
                    assert!(set.0.contains(&l) || set.1.contains(&r));
                }
            }
        }
    }

    #[test]
    fn test_maximum_independent_set() {
        let mut rng = Xorshift::default();
        for _ in 0..Q {
            rand!(rng, n: 4..=N, m: 4..=M);
            let lr = gen_graph(n, m, &mut rng);
            let mut ans = 0usize;
            for bitl in 0usize..1 << n {
                for bitr in 0usize..1 << m {
                    if lr
                        .iter()
                        .all(|&(l, r)| bitl & (1 << l) == 0 || bitr & (1 << r) == 0)
                    {
                        chmax!(ans, (bitl.count_ones() + bitr.count_ones()) as usize);
                    }
                }
            }
            for mut bm in matchers(n, m, &lr) {
                let set = bm.maximum_independent_set();
                assert_eq!(ans, set.0.len() + set.1.len());
                for &(l, r) in &lr {
                    assert!(!set.0.contains(&l) || !set.1.contains(&r));
                }
            }
        }
    }
}
