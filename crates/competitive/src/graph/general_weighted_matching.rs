use super::GeneralMatching;
use std::{
    collections::VecDeque,
    mem::{replace, swap, take},
    ops::{Add, Div, Shl, Shr, Sub},
};

const NONE: usize = usize::MAX;
// Vertex prices are at most twice the maximum weight, as is the search time.
// Each lazy outer price includes at most one extra search time.
const SMALL_MAX: i64 = i32::MAX as i64 / 8;
const MEDIUM_MAX: i64 = i64::MAX / 8;

#[derive(Debug, Clone)]
pub struct GeneralWeightedMatching {
    weight: Weights,
    solution: Option<(i64, Vec<Edge>)>,
}

impl GeneralWeightedMatching {
    pub fn new(size: usize) -> Self {
        Self {
            weight: Weights::Sparse(size, Vec::new()),
            solution: None,
        }
    }
    #[inline]
    pub fn add_edge(&mut self, u: usize, v: usize, w: i64) {
        if let Weights::Sparse(n, edges) = &mut self.weight {
            assert!(u < *n && v < *n);
            if u == v || w <= 0 {
                return;
            }
            self.solution = None;
            if edges.len() < n.saturating_mul(*n) / 10 {
                edges.push((u as u32, v as u32, w));
                return;
            }
            let prev = take(edges);
            self.weight = Weights::Small(vec![vec![0; *n]; *n]);
            for (s, t, w) in prev {
                self.add_edge(s as usize, t as usize, w);
            }
        }
        if w > SMALL_MAX && u != v {
            match &self.weight {
                Weights::Small(rows) if w <= MEDIUM_MAX => {
                    self.weight = Weights::Medium(widen(rows))
                }
                Weights::Small(rows) => self.weight = Weights::Large(widen(rows)),
                Weights::Medium(rows) if w > MEDIUM_MAX => {
                    self.weight = Weights::Large(widen(rows))
                }
                _ => {}
            }
        }
        let changed = match &mut self.weight {
            Weights::Sparse(..) => unreachable!(),
            Weights::Small(rows) => add_edge(rows, u, v, w.max(0) as i32),
            Weights::Medium(rows) => add_edge(rows, u, v, w),
            Weights::Large(rows) => add_edge(rows, u, v, i128::from(w)),
        };
        if changed {
            self.solution = None;
        }
    }
    pub fn from_edges(size: usize, edges: &[(usize, usize, i64)]) -> Self {
        let mut gm = Self::new(size);
        for &(u, v, w) in edges {
            gm.add_edge(u, v, w);
        }
        gm
    }
    /// Returns the maximum weight and pairs (u, v) with u < v, sorted by u.
    /// The total weight must fit in i64.
    pub fn maximum_weight_matching(&mut self) -> (i64, Vec<(usize, usize)>) {
        self.solution
            .get_or_insert_with(|| match &self.weight {
                Weights::Sparse(n, edges) => Self::sparse(*n, edges),
                Weights::Small(rows) => Search::solve(rows),
                Weights::Medium(rows) => Search::solve(rows),
                Weights::Large(rows) => Search::solve(rows),
            })
            .clone()
    }

    fn sparse(n: usize, edges: &[(u32, u32, i64)]) -> (i64, Vec<Edge>) {
        let maximum = edges.iter().map(|e| e.2).max().unwrap_or(0);
        if edges.len() <= u32::MAX as usize && edges.iter().all(|e| e.2 == maximum) {
            let mut g = GeneralMatching::new(n);
            for &(u, v, _) in edges {
                g.add_edge(u as usize, v as usize);
            }
            let m = g.maximum_matching();
            return (
                i64::try_from(m.len() as i128 * i128::from(maximum)).unwrap(),
                m,
            );
        }
        if edges.len() <= n
            && let Some(ans) = Self::pseudoforest(n, edges)
        {
            return ans;
        }

        if maximum <= SMALL_MAX {
            Search::<i32>::solve_sparse::<i64>(n, edges, |w| w as i32)
        } else if maximum <= MEDIUM_MAX {
            // The auction scales prices by twice the smallest power of two at least n.
            if maximum <= (i64::MAX / 4) >> (n.next_power_of_two().trailing_zeros() + 1) {
                Search::solve_sparse::<i64>(n, edges, |w| w)
            } else {
                Search::solve_sparse::<i128>(n, edges, |w| w)
            }
        } else {
            Search::solve_sparse::<i128>(n, edges, i128::from)
        }
    }

    fn pseudoforest(size: usize, edges: &[(u32, u32, i64)]) -> Option<(i64, Vec<Edge>)> {
        // After removing a leaf its parent gains an outside option worth
        // max(0, weight - offer). XOR recovers the sole remaining edge.
        #[derive(Clone, Copy, Default)]
        struct Node {
            degree: u32,
            neighbor: u32,
            weight: i64,
            offer: i64,
        }
        let mut nodes = vec![Node::default(); size];
        for &(u, v, w) in edges {
            for (u, v) in [(u, v), (v, u)] {
                let x = &mut nodes[u as usize];
                x.degree += 1;
                x.neighbor ^= v;
                x.weight ^= w;
            }
        }
        let mut leaves: Vec<_> = nodes
            .iter()
            .enumerate()
            .filter_map(|(i, x)| (x.degree == 1).then_some(i))
            .collect();
        let mut count = edges.len();
        let mut order = Vec::with_capacity(count);
        let mut total = 0i128;
        while let Some(u) = leaves.pop() {
            let Node {
                degree,
                neighbor: v,
                weight: w,
                offer,
            } = nodes[u];
            if degree == 0 {
                continue;
            }
            count -= 1;
            nodes[u].degree = 0;
            let x = &mut nodes[v as usize];
            x.degree -= 1;
            x.neighbor ^= u as u32;
            x.weight ^= w;
            if x.degree == 1 {
                leaves.push(v as usize);
            }
            if w - offer > x.offer {
                total += i128::from(w - offer - x.offer);
                x.offer = w - offer;
                order.push((u, v as usize));
            }
        }
        if count != 0 {
            if nodes.iter().any(|x| x.degree > 2) {
                return None;
            }
            // The remaining components are cycles. Each endpoint forfeits
            // its tree offer when matched on the cycle.
            let mut cycle = Vec::new();
            for &(start, mut v, mut w) in edges {
                if nodes[start as usize].degree == 0 || nodes[v as usize].degree == 0 {
                    continue;
                }
                cycle.clear();
                let mut u = start;
                loop {
                    let x = &nodes[u as usize];
                    let y = &nodes[v as usize];
                    let gain = ((w - x.offer).max(0) - y.offer).max(0);
                    cycle.push((u, v, gain));
                    (u, v, w) = (v, y.neighbor ^ u, y.weight ^ w);
                    nodes[u as usize].degree = 0;
                    if u == start {
                        break;
                    }
                }
                // At least one of the edges incident to start is absent.
                let path = |arcs: &[(u32, u32, i64)], order: &mut Vec<Edge>| {
                    let mut prev = 0;
                    let mut sum = 0i128;
                    for &(u, v, gain) in arcs {
                        prev = (gain - prev).max(0);
                        if prev > 0 {
                            order.push((u as usize, v as usize));
                            sum += i128::from(prev);
                        }
                    }
                    sum
                };
                let begin = order.len();
                let left = path(&cycle[1..], &mut order);
                let middle = order.len();
                let right = path(&cycle[..cycle.len() - 1], &mut order);
                if left >= right {
                    order.truncate(middle);
                } else {
                    order.drain(begin..middle);
                }
                total += left.max(right);
            }
        }
        let mut mate = vec![NONE; size];
        for (u, v) in order.into_iter().rev() {
            if mate[v] == NONE {
                mate[v] = u;
                mate[u] = v;
            }
        }
        let pairs = mate
            .into_iter()
            .enumerate()
            .filter(|&(u, v)| u < v && v != NONE)
            .collect();
        Some((total.try_into().unwrap(), pairs))
    }
}

#[derive(Debug, Clone)]
enum Weights {
    Sparse(usize, Vec<(u32, u32, i64)>),
    Small(Vec<Vec<i32>>),
    Medium(Vec<Vec<i64>>),
    Large(Vec<Vec<i128>>),
}

fn widen<T, U>(rows: &[Vec<T>]) -> Vec<Vec<U>>
where
    T: Copy,
    U: From<T>,
{
    rows.iter()
        .map(|row| row.iter().copied().map(U::from).collect())
        .collect()
}

fn add_edge<T>(weight: &mut [Vec<T>], u: usize, v: usize, w: T) -> bool
where
    T: Copy + Ord,
{
    let prev = &mut weight[u][v];
    if u == v || w <= *prev {
        return false;
    }
    *prev = w;
    weight[v][u] = w;
    true
}

trait Graph<T> {
    fn neighbors(&self, u: usize) -> impl Iterator<Item = (usize, T)>;
    fn weight(&self, u: usize, v: usize) -> T;
}

impl<T> Graph<T> for [Vec<T>]
where
    T: Cost,
{
    fn neighbors(&self, u: usize) -> impl Iterator<Item = (usize, T)> {
        self[u].iter().copied().enumerate()
    }
    fn weight(&self, u: usize, v: usize) -> T {
        self[u][v]
    }
}

struct Sparse<T> {
    start: Vec<usize>,
    adj: Vec<(u32, T)>,
}

impl<T> Graph<T> for Sparse<T>
where
    T: Cost,
{
    fn neighbors(&self, u: usize) -> impl Iterator<Item = (usize, T)> {
        self.adj[self.start[u]..self.start[u + 1]]
            .iter()
            .map(|&(v, w)| (v as usize, w))
    }
    fn weight(&self, u: usize, v: usize) -> T {
        let (u, v) = if self.start[u + 1] - self.start[u] > self.start[v + 1] - self.start[v] {
            (v, u)
        } else {
            (u, v)
        };
        self.neighbors(u)
            .filter_map(|(x, w)| (x == v).then_some(w))
            .max()
            .unwrap_or(T::from(0))
    }
}

trait Cost:
    Copy
    + Ord
    + From<i32>
    + Shl<u32, Output = Self>
    + Shr<u32, Output = Self>
    + TryFrom<i128>
    + Into<i128>
    + Add<Output = Self>
    + Sub<Output = Self>
    + Div<Output = Self>
{
    type Wide: Cost + From<Self>;
    const INF: Self;
}
impl Cost for i32 {
    type Wide = i64;
    const INF: Self = i32::MAX;
}
impl Cost for i64 {
    type Wide = i128;
    const INF: Self = i64::MAX;
}
impl Cost for i128 {
    type Wide = i128;
    const INF: Self = i128::MAX;
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Label {
    Free,
    Outer,
    Inner,
}

type Edge = (usize, usize);

struct Blossom<T> {
    base: usize,
    offset: T,
    dual: T,
    label: Label,
    link: Edge,
    len: usize,
    leaves: (usize, usize),
    // Starting at the base, each child stores its edge to the next child.
    cycle: Vec<(usize, Edge)>,
}

impl<T> Blossom<T> {
    fn vertices<'a>(&self, next: &'a [usize]) -> impl Iterator<Item = usize> + 'a {
        let (first, last) = self.leaves;
        std::iter::successors(Some(first), move |&v| (v != last).then(|| next[v]))
    }
}
struct Search<T> {
    parent: Vec<usize>,
    next: Vec<usize>,
    active: Vec<usize>,
    touched: Vec<usize>,
    epoch: usize,

    mate: Vec<usize>,
    scans: usize,
    dual: Vec<T>,
    top: Vec<usize>,
    owner: Vec<usize>,
    nodes: Vec<Blossom<T>>,
    free: Vec<usize>,
    seen: Vec<usize>,
    queue: Vec<usize>,
    scanned: Vec<bool>,
    slack: Vec<T>,
    from: Vec<usize>,
    events: Vec<Vec<(T, usize, usize)>>,
    now: T,
    limit: T,
    end: Edge,
}

impl<T> Search<T>
where
    T: Cost,
{
    fn solve(weight: &[Vec<T>]) -> (i64, Vec<Edge>) {
        let (dual, assign) = Self::assignment(weight);
        let mut search = Self::new(dual, vec![NONE; weight.len()]);
        search.seed_cycles(weight, assign);
        search.finish(weight, false).unwrap()
    }

    fn solve_sparse<W>(
        n: usize,
        edges: &[(u32, u32, i64)],
        convert: impl Fn(i64) -> T,
    ) -> (i64, Vec<Edge>)
    where
        W: Cost + From<T>,
    {
        let mut start = vec![0usize; n + 1];
        for &(u, v, _) in edges {
            start[u as usize] += 1;
            start[v as usize] += 1;
        }
        let mut sum = 0;
        for a in &mut start {
            sum += *a;
            *a = sum;
        }
        let mut adj = vec![(0, T::from(0)); edges.len() * 2];
        for &(u, v, w) in edges {
            let w = convert(w);
            for (u, v) in [(u as usize, v), (v as usize, u)] {
                start[u] -= 1;
                adj[start[u]] = (v, w);
            }
        }
        let mut id = vec![NONE; n];
        let mut vertex = Vec::with_capacity(n);
        let mut graph = Sparse {
            start: Vec::with_capacity(n + 1),
            adj: Vec::with_capacity(adj.len()),
        };
        let mut dual = Vec::with_capacity(n);
        for root in 0..n {
            if id[root] != NONE {
                continue;
            }
            let mut i = vertex.len();
            id[root] = i;
            vertex.push(root);
            while i < vertex.len() {
                let v = vertex[i];
                graph.start.push(graph.adj.len());
                let mut price = T::from(0);
                for &(u, w) in &adj[start[v]..start[v + 1]] {
                    let u = u as usize;
                    if id[u] == NONE {
                        id[u] = vertex.len();
                        vertex.push(u);
                    }
                    graph.adj.push((id[u] as u32, w));
                    price = price.max(w);
                }
                dual.push(price);
                i += 1;
            }
        }
        graph.start.push(graph.adj.len());
        drop(adj);
        drop(start);
        drop(id);
        let mut mate = vec![NONE; n];
        let mut order: Vec<_> = (0..n).collect();
        order.sort_unstable_by_key(|&v| std::cmp::Reverse(dual[v]));
        for u in order {
            if mate[u] != NONE {
                continue;
            }
            let mut value = T::from(0);
            let mut best = NONE;
            for (v, w) in graph.neighbors(u) {
                let c = w + w - dual[v];
                if c > value || (c == value && mate[v] == NONE) {
                    value = c;
                    best = v;
                }
            }
            dual[u] = value;
            if best != NONE && mate[best] == NONE {
                mate[u] = best;
                mate[best] = u;
            }
        }
        // Restart from a symmetric assignment if the amount of repeated
        // scanning outgrows progress through the roots.
        let (total, pairs) = Self::new(dual, mate)
            .finish(&graph, true)
            .unwrap_or_else(|| {
                let (dual, assign) = Self::sparse_assignment::<W>(&graph);
                let mut search = Self::new(dual, vec![NONE; n]);
                search.seed_cycles(&graph, assign);
                search.finish(&graph, false).unwrap()
            });

        let mut mate = vec![NONE; n];
        for (u, v) in pairs {
            let (u, v) = (vertex[u], vertex[v]);
            mate[u.min(v)] = u.max(v);
        }
        let pairs = mate
            .into_iter()
            .enumerate()
            .filter(|&(_, v)| v != NONE)
            .collect();
        (total, pairs)
    }

    // Fit additive upper bounds w(i,j) <= row[i] + col[j] along a spanning
    // forest of the bipartite graph. A large discrepancy leaves little
    // improvement over starting the auction at the maximum weight.
    fn initial_prices(
        graph: &Sparse<T>,
        maximum: T,
        tolerance: T,
        assign: &mut [usize],
        rev: &mut [usize],
    ) -> Option<(Vec<T>, Vec<T>)> {
        let n = assign.len();
        let zero = T::from(0);
        let mut row = vec![T::INF; n];
        let mut col = vec![T::INF; n];
        let mut queue = Vec::new();

        for root in 0..n {
            if col[root] != T::INF {
                continue;
            }
            col[root] = zero;
            queue.clear();
            queue.push(root);
            let mut lo = zero;
            let mut head = 0;
            while head < queue.len() {
                let j = queue[head];
                head += 1;
                for (i, w) in graph.neighbors(j) {
                    if row[i] != T::INF {
                        continue;
                    }
                    row[i] = w - col[j];
                    for (k, v) in graph.neighbors(i) {
                        let p = v - row[i];
                        if col[k] == T::INF {
                            if p > maximum || p < zero - maximum {
                                return None;
                            }
                            col[k] = p;
                            lo = lo.min(p);
                            queue.push(k);
                        } else if col[k] > p + tolerance || p > col[k] + tolerance {
                            return None;
                        }
                    }
                }
            }
            for &j in &queue {
                col[j] = col[j] - lo;
            }
        }
        for (i, x) in row.iter_mut().enumerate() {
            *x = graph
                .neighbors(i)
                .map(|(j, w)| w - col[j])
                .max()
                .unwrap_or(zero)
                .max(zero);
        }

        let mut seen = vec![NONE; n];
        let mut from = vec![NONE; n];
        for (i, x) in assign.iter_mut().enumerate() {
            if let Some((j, _)) = graph.neighbors(i).find(|&(j, _)| rev[j] == NONE) {
                *x = j;
                rev[j] = i;
            }
        }
        // Stop fitting if it costs as many edge scans as a cold scaling pass per bit.
        let mut budget = graph
            .adj
            .len()
            .saturating_mul((128 - maximum.into().leading_zeros()) as usize);
        loop {
            queue.clear();
            seen.fill(NONE);
            for (i, &j) in assign.iter().enumerate() {
                if j == NONE {
                    queue.push(i);
                    seen[i] = i;
                }
            }
            let mut done = true;
            let mut head = 0;
            while head < queue.len() {
                let i = queue[head];
                head += 1;
                if assign[seen[i]] != NONE {
                    continue;
                }
                budget = budget.checked_sub(graph.start[i + 1] - graph.start[i])?;
                for (mut j, _) in graph.neighbors(i) {
                    let u = rev[j];
                    if u == NONE {
                        from[j] = i;
                        while j != NONE {
                            let i = from[j];
                            rev[j] = i;
                            j = replace(&mut assign[i], j);
                        }
                        done = false;
                        break;
                    }
                    if seen[u] == NONE {
                        seen[u] = seen[i];
                        from[j] = i;
                        queue.push(u);
                    }
                }
            }
            if done {
                break;
            }
        }
        // In a maximum cardinality assignment no exposed row can reach
        // an exposed column. Moving the hole to the cheapest reachable row
        // lets us transfer its price to every column in this closed set.
        let mut shift = vec![zero; n];
        let (mut left, mut right) = (assign, rev);
        for _ in 0..2 {
            seen.fill(NONE);
            shift.fill(zero);
            for root in 0..n {
                if left[root] != NONE || shift[root] == row[root] {
                    continue;
                }
                queue.clear();
                queue.push(root);
                seen[root] = root;
                let mut head = 0;
                let mut end = root;
                while head < queue.len() {
                    let i = queue[head];
                    head += 1;
                    budget = budget.checked_sub(graph.start[i + 1] - graph.start[i])?;
                    if row[i] < row[end] {
                        end = i;
                    }
                    for (v, _) in graph.neighbors(i) {
                        let u = right[v];
                        if seen[u] != root && shift[u] < row[end] {
                            seen[u] = root;
                            from[v] = i;
                            queue.push(u);
                        }
                    }
                }
                for &u in &queue {
                    shift[u] = shift[u].max(row[end]);
                }
                let mut j = replace(&mut left[end], NONE);
                while j != NONE {
                    let i = from[j];
                    right[j] = i;
                    j = replace(&mut left[i], j);
                }
            }
            for i in 0..n {
                row[i] = row[i] - shift[i];
                if left[i] != NONE {
                    col[left[i]] = col[left[i]] + shift[i];
                }
            }
            swap(&mut row, &mut col);
            swap(&mut left, &mut right);
        }
        Some((row, col))
    }

    // Matched arcs stay tight. A bid raises the best column price until
    // the row is within epsilon of its next best distinct alternative.
    fn sparse_assignment<W>(graph: &Sparse<T>) -> (Vec<T>, Vec<usize>)
    where
        W: Cost + From<T>,
    {
        let n = graph.start.len() - 1;
        let zero = W::from(T::from(0));
        let mut col = vec![zero; n];
        let mut row = vec![zero; n];
        let mut assign = vec![NONE; n];
        let mut rev = vec![NONE; n];
        let mut q = VecDeque::with_capacity(n);
        let one = W::from(T::from(1));
        // At most 3 * maximum * 2^shift, where shift <= 33.
        let shift = n.next_power_of_two().trailing_zeros() + 1;
        let unit = one << shift;
        let maximum = graph.adj.iter().map(|e| e.1).max().unwrap();
        let spread = maximum - graph.adj.iter().map(|e| e.1).min().unwrap();
        let tolerance = maximum >> 6;
        let gap = if spread > tolerance
            && let Some((x, y)) =
                Self::initial_prices(graph, maximum, tolerance, &mut assign, &mut rev)
        {
            let mut gap = T::from(0);
            for (i, &j) in assign.iter().enumerate() {
                if j != NONE {
                    let w = graph.weight(i, j);
                    gap = gap.max(x[i] + y[j] - w);
                    let p = y[j].min(w);
                    col[j] = W::from(p) << shift;
                    row[i] = W::from(w - p) << shift;
                }
            }
            gap
        } else {
            assign.fill(NONE);
            rev.fill(NONE);
            (spread >> 3).max(T::from(1))
        };
        let mut eps = W::from(gap) << shift;
        // A narrow weight range need not imply small price changes if
        // several rows compete for too few columns.
        let mut credit = n.saturating_mul((128 - maximum.into().leading_zeros()) as usize);
        loop {
            eps = (eps >> 2).max(one);
            for i in 0..n {
                let limit = row[i] + eps;
                if graph
                    .neighbors(i)
                    .any(|(j, w)| (W::from(w) << shift) > limit + col[j])
                {
                    if assign[i] != NONE {
                        rev[assign[i]] = NONE;
                        assign[i] = NONE;
                    }
                    q.push_back(i);
                }
            }
            for pass in 0..2 {
                if pass != 0 {
                    for i in 0..n {
                        if assign[i] == NONE && row[i] > zero {
                            q.push_back(i);
                        }
                    }
                }
                while let Some(i) = q.pop_front() {
                    if credit == 0 {
                        eps = W::from(maximum) << (shift - 2);
                        credit = usize::MAX;
                    }
                    credit -= 1;
                    let mut best = zero;
                    let mut next = zero;
                    let mut v = NONE;
                    for (j, w) in graph.neighbors(i) {
                        let b = (W::from(w) << shift) - col[j];
                        let candidate = if j == v { zero } else { b.min(best) };
                        next = next.max(candidate);
                        v = if b > best { j } else { v };
                        best = best.max(b);
                    }
                    if v == NONE {
                        row[i] = zero;
                        continue;
                    }
                    row[i] = (next - eps).max(zero);
                    col[v] = col[v] + (best - row[i]);
                    let old = replace(&mut rev[v], i);
                    if old != NONE {
                        assign[old] = NONE;
                        q.push_back(old);
                    }
                    assign[i] = v;
                }
                swap(&mut row, &mut col);
                swap(&mut assign, &mut rev);
            }
            credit = usize::MAX;
            // Round down on the left, up on the right. A violated arc
            // forces a one-unit transfer on the matched arc. At eps = 1
            // a common rounding threshold avoiding all n column residues
            // exists since unit > n, so propagation must succeed.
            if eps < unit {
                let mut left: Vec<_> = row.iter().map(|&v| v >> shift).collect();
                let mut right: Vec<_> = col.iter().map(|&v| (v + unit - one) >> shift).collect();
                q.extend(0..n);
                let mut ok = true;
                'repair: while let Some(j) = q.pop_back() {
                    for (i, w) in graph.neighbors(j) {
                        if left[i] + right[j] < W::from(w) {
                            let v = assign[i];
                            if v == NONE || left[i] > (row[i] >> shift) || right[v] == zero {
                                ok = false;
                                break 'repair;
                            }
                            left[i] = left[i] + one;
                            right[v] = right[v] - one;
                            q.push_back(v);
                        }
                    }
                }
                q.clear();
                if ok {
                    let mut free = (0..n).filter(|&j| assign[j] == NONE);
                    for v in &mut rev {
                        if *v == NONE {
                            *v = free.next().unwrap();
                        }
                    }
                    let dual = left
                        .into_iter()
                        .zip(right)
                        .map(|(a, b)| T::try_from((a + b).into()).ok().unwrap())
                        .collect();
                    return (dual, rev);
                }
            }
        }
    }

    fn new(dual: Vec<T>, mate: Vec<usize>) -> Self {
        let n = dual.len();
        Self {
            mate,
            scans: 0,
            parent: vec![NONE; n + n / 2],
            next: vec![NONE; n],
            active: Vec::new(),
            touched: Vec::new(),
            epoch: 0,
            dual,
            top: (0..n).collect(),
            owner: (0..n).collect(),
            nodes: (0..n + n / 2)
                .map(|v| Blossom {
                    offset: T::from(0),
                    base: v,
                    dual: T::from(0),
                    label: Label::Free,
                    link: (NONE, NONE),
                    len: 1,
                    leaves: (v, v),
                    cycle: Vec::new(),
                })
                .collect(),
            free: (n..n + n / 2).collect(),
            seen: vec![0; n + n / 2],
            queue: Vec::new(),
            scanned: vec![false; n],
            slack: vec![T::from(0); n],
            from: vec![NONE; n],
            events: vec![Vec::new(); 65],
            now: T::from(0),
            limit: T::from(0),
            end: (NONE, NONE),
        }
    }

    fn finish(
        mut self,
        weight: &(impl Graph<T> + ?Sized),
        greedy: bool,
    ) -> Option<(i64, Vec<Edge>)> {
        let n = self.dual.len();
        let mut roots: Vec<_> = (0..n)
            .filter(|&v| self.mate[v] == NONE && self.dual[v] > T::from(0))
            .collect();
        // Starting with large blossoms leaves more nearby exposed targets
        // for searches that would otherwise scan many vertices.
        if !greedy {
            roots.sort_unstable_by_key(|&v| std::cmp::Reverse(self.nodes[self.root(v)].len));
        }
        for v in roots {
            if self.mate[v] == NONE {
                if greedy && self.scans > v.saturating_mul(4) {
                    return None;
                }
                self.search(weight, v);
            }
        }
        // Missing edges have weight zero in the completed assignment.
        let mut total = 0i128;
        let mut pairs = Vec::with_capacity(n / 2);
        for (u, v) in self.mate.into_iter().enumerate() {
            if u < v && v != NONE {
                let w = weight.weight(u, v);
                if w == T::from(0) {
                    continue;
                }
                total += w.into();
                pairs.push((u, v));
            }
        }
        Some((total.try_into().unwrap(), pairs))
    }

    fn assignment(weight: &[Vec<T>]) -> (Vec<T>, Vec<usize>) {
        #[cfg(target_arch = "x86_64")]
        if is_x86_feature_detected!("avx512f") {
            return unsafe { Self::assignment_avx512(weight) };
        } else if is_x86_feature_detected!("avx2") {
            return unsafe { Self::assignment_avx2(weight) };
        }
        Self::assignment_inner(weight)
    }
    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2")]
    fn assignment_avx2(weight: &[Vec<T>]) -> (Vec<T>, Vec<usize>) {
        Self::assignment_inner(weight)
    }
    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx512f")]
    fn assignment_avx512(weight: &[Vec<T>]) -> (Vec<T>, Vec<usize>) {
        Self::assignment_inner(weight)
    }

    #[inline(always)]
    fn assignment_inner(weight: &[Vec<T>]) -> (Vec<T>, Vec<usize>) {
        let n = weight.len();
        // Estimate additive vertex prices from the mean residual of real
        // edges, then balance the largest residual before matching rows.
        let mut col = vec![T::from(0); n];
        let mut row = vec![T::from(0); n];
        for pass in 0..24 {
            swap(&mut row, &mut col);
            for (i, ws) in weight.iter().enumerate() {
                if pass < 4 {
                    let mut sum = T::Wide::from(T::from(0));
                    let mut cnt = 0u32;
                    for (&w, &p) in ws.iter().zip(&row) {
                        sum = sum + T::Wide::from(if w > T::from(0) { w - p } else { T::from(0) });
                        cnt += u32::from(w > T::from(0));
                    }
                    col[i] = T::try_from(sum.into() / i128::from(cnt.max(1)))
                        .ok()
                        .unwrap();
                    continue;
                }
                let p = ws.iter().zip(&row).map(|(&w, &c)| w - c).max().unwrap();
                col[i] = ((row[i] + p) / T::from(2)).max(T::from(0));
            }
        }
        let mut assign = vec![NONE; n];
        let mut rev = vec![NONE; n];
        let mut from = vec![0u32; n];
        let mut visited = Vec::new();
        let mut free = Vec::new();
        let mut dist = vec![T::from(0); n];
        let inf = T::INF;
        for i in 0..n {
            let price = weight[i]
                .iter()
                .zip(&col)
                .map(|(&w, &c)| w - c)
                .max()
                .unwrap()
                .max(T::from(0));
            row[i] = price;
            for (j, (&w, &p)) in weight[i].iter().zip(&col).enumerate() {
                if price + p == w && rev[j] == NONE {
                    assign[i] = j;
                    rev[j] = i;
                    break;
                }
            }
        }
        // Each pass matches all rows of positive price. Transposing the
        // symmetric matrix exchanges the two sides without copying weights.
        for _ in 0..2 {
            free.clear();
            free.extend((0..n).filter(|&j| rev[j] == NONE));
            for root in 0..n {
                if assign[root] != NONE || row[root] == T::from(0) {
                    continue;
                }
                visited.clear();
                dist.fill(inf);
                let mut end = root;
                let mut limit = row[root];
                let mut i = root;
                let mut d = T::from(0);
                let mut j = loop {
                    // d is the distance to row i. Settled columns cannot improve or become the minimum.
                    let price = d + row[i];
                    if price < limit {
                        limit = price;
                        end = i;
                    }
                    let mut least = inf;
                    for (((x, src), &c), &w) in
                        dist.iter_mut().zip(&mut from).zip(&col).zip(&weight[i])
                    {
                        let cand = price + c - w;
                        *src = if cand < *x { i as u32 } else { *src };
                        *x = (*x).min(cand);
                        least = least.min(if *x >= T::from(0) { *x } else { inf });
                    }
                    if least >= limit {
                        d = limit;
                        break NONE;
                    }
                    d = least;
                    if let Some(k) = free.iter().position(|&j| dist[j] == d) {
                        break free.swap_remove(k);
                    }
                    let j = dist.iter().position(|&x| x == d).unwrap();
                    visited.push((j, d));
                    dist[j] = T::from(-1);
                    i = rev[j];
                };
                row[root] = row[root] - d;
                for &(v, t) in &visited {
                    let delta = d - t;
                    col[v] = col[v] + delta;
                    row[rev[v]] = row[rev[v]] - delta;
                }
                if j == NONE {
                    if root == end {
                        continue;
                    }
                    j = replace(&mut assign[end], NONE);
                }
                loop {
                    let i = from[j] as usize;
                    rev[j] = i;
                    j = replace(&mut assign[i], j);
                    if i == root {
                        break;
                    }
                }
            }
            swap(&mut row, &mut col);
            swap(&mut assign, &mut rev);
        }
        for v in &mut rev {
            if *v == NONE {
                *v = free.pop().unwrap();
            }
        }
        let dual = row.into_iter().zip(col).map(|(a, b)| a + b).collect();
        (dual, rev)
    }

    // The symmetric assignment and its transpose are both optimal. Every arc
    // is therefore tight for the sum of row and column prices (twice the dual).
    fn seed_cycles(&mut self, weight: &(impl Graph<T> + ?Sized), mut assign: Vec<usize>) {
        let n = assign.len();
        let mut odd = vec![NONE; n];
        let mut cycles = Vec::new();
        let mut members = Vec::new();
        for i in 0..n {
            members.clear();
            let mut u = i;
            while assign[u] != NONE {
                members.push(u);
                u = replace(&mut assign[u], NONE);
            }
            for &[u, v] in members.as_chunks().0 {
                self.mate[u] = v;
                self.mate[v] = u;
            }
            if members.len() > 1 && members.len() % 2 == 1 {
                for &v in &members {
                    odd[v] = cycles.len();
                }
                cycles.push(take(&mut members));
            }
        }
        // Share slack between pending cycles. An outside vertex can raise its
        // price up to the edge weight, at the cost of losing its current mate.
        for (index, mut leaves) in cycles.into_iter().enumerate() {
            leaves.rotate_right(1);
            let mut delta = T::INF;
            for &u in &leaves {
                delta = delta.min(self.dual[u]);
                for (v, w) in weight.neighbors(u) {
                    if odd[v] != index {
                        let other = if odd[v] == NONE {
                            self.dual[v].max(w)
                        } else {
                            self.dual[v]
                        };
                        let slack = self.dual[u] + other - w - w;
                        delta = delta.min(if odd[v] > index && odd[v] != NONE {
                            slack / T::from(2)
                        } else {
                            slack
                        });
                    }
                }
            }
            let id = self.free.pop().unwrap();
            let mut cycle = Vec::with_capacity(leaves.len());
            for (k, &u) in leaves.iter().enumerate() {
                self.parent[u] = id;
                self.top[u] = leaves[0];
                self.owner[leaves[0]] = id;
                self.next[u] = leaves[(k + 1) % leaves.len()];
                self.dual[u] = self.dual[u] - delta;
                for (v, w) in weight.neighbors(u) {
                    if odd[v] == NONE && self.dual[v] < w + w - self.dual[u] {
                        self.dual[v] = w + w - self.dual[u];
                        let m = replace(&mut self.mate[v], NONE);
                        if m != NONE {
                            self.mate[m] = NONE;
                        }
                    }
                }
                cycle.push((u, (u, leaves[(k + 1) % leaves.len()])));
            }
            self.nodes[id] = Blossom {
                offset: T::from(0),
                base: leaves[0],
                len: leaves.len(),
                leaves: (leaves[0], *leaves.last().unwrap()),
                cycle,
                dual: delta,
                label: Label::Free,
                link: (NONE, NONE),
            };
        }
    }

    // During a search the actual outer price is dual[v] - now, and the
    // inner price is dual[v] + offset + now. The offset is shared so a chain
    // of inner expansions does not update every leaf at each level.
    fn outer(&mut self, b: usize) {
        let x = &mut self.nodes[b];
        self.active.push(b);
        x.label = Label::Outer;
        x.dual = x.dual - self.now;
        for v in x.vertices(&self.next) {
            self.dual[v] = self.dual[v] + self.now;
            if self.dual[v] < self.limit {
                self.limit = self.dual[v];
                self.end = (v, NONE);
            }
            self.queue.push(v);
        }
    }

    fn inner(&mut self, b: usize, link: Edge) {
        let x = &mut self.nodes[b];
        self.active.push(b);
        x.label = Label::Inner;
        x.link = link;
        x.dual = x.dual + self.now;
        x.offset = x.offset - self.now;
        if !x.cycle.is_empty() && x.dual < self.limit {
            Self::schedule(&mut self.events, self.now, (x.dual, NONE, b));
        }
    }

    fn release(&mut self, b: usize) {
        let x = &mut self.nodes[b];
        let delta = match x.label {
            Label::Free => return,
            Label::Outer => T::from(0) - self.now,
            Label::Inner => self.now,
        };
        x.dual = x.dual - delta;
        let delta = delta + replace(&mut x.offset, T::from(0));
        for v in x.vertices(&self.next) {
            self.dual[v] = self.dual[v] + delta;
        }
        x.label = Label::Free;
    }

    fn schedule(events: &mut [Vec<(T, usize, usize)>], now: T, event: (T, usize, usize)) {
        // The search ends by time 2 * max_weight, which fits in u64.
        let diff = (now.into() ^ event.0.into()) as u64;
        let b = (64 - diff.leading_zeros()) as usize;
        events[b].push(event);
    }

    fn pop(&mut self) -> Option<(T, usize, usize)> {
        // Contractions can invalidate a whole bucket. Discard internal edges
        // before redistributing events around the next search time.
        while self.events[0].is_empty() {
            let b = self.events.iter().position(|x| !x.is_empty())?;
            let (lower, rest) = self.events.split_at_mut(b);
            let bucket = &mut rest[0];
            bucket.retain(|&(t, u, v)| t < self.limit && (u == NONE || self.top[u] != self.top[v]));
            if let Some(now) = bucket.iter().map(|x| x.0).min() {
                self.now = now;
                for e in bucket.drain(..) {
                    Self::schedule(lower, now, e);
                }
            }
        }
        self.events[0].pop()
    }

    fn root(&self, v: usize) -> usize {
        self.owner[self.top[v]]
    }

    // End at an exposed blossom or leave a zero-price vertex unmatched.
    fn search(&mut self, weight: &(impl Graph<T> + ?Sized), root: usize) {
        self.queue.clear();

        self.events.iter_mut().for_each(Vec::clear);
        self.now = T::from(0);
        self.limit = self.dual[root];
        self.end = (root, NONE);
        self.outer(self.root(root));
        'search: while self.now < self.limit {
            while let Some(u) = self.queue.pop() {
                let a = self.root(u);
                let d = self.dual[u];
                self.scans += 1;
                self.scanned[u] = true;
                self.from[u] = NONE;
                for (v, w) in weight.neighbors(u) {
                    if w == T::from(0) {
                        continue;
                    }

                    let key = d - w - w;
                    let time = key + self.dual[v];
                    if time >= self.limit + self.limit {
                        continue;
                    }
                    let b = self.root(v);
                    if self.scanned[v] {
                        // Outer blossoms can only merge, so an earlier edge
                        // from the same blossom dominates a more expensive one.
                        if a != b
                            && (self.from[v] == NONE
                                || key < self.slack[v]
                                || self.top[self.from[v]] != self.top[u])
                        {
                            self.slack[v] = key;
                            self.from[v] = u;
                            Self::schedule(&mut self.events, self.now, (time / T::from(2), u, v));
                        }
                    } else if time < self.limit && (self.from[v] == NONE || key < self.slack[v]) {
                        if self.from[v] == NONE {
                            self.touched.push(v);
                        }
                        self.slack[v] = key;
                        self.from[v] = u;
                        if self.nodes[b].label == Label::Free {
                            if self.mate[self.nodes[b].base] == NONE {
                                self.limit = time;
                                self.end = (u, v);
                                if time == self.now {
                                    break 'search;
                                }
                            } else {
                                Self::schedule(&mut self.events, self.now, (time, u, v));
                            }
                        }
                    }
                }
            }
            while let Some((time, u, v)) = self.pop() {
                if time >= self.limit {
                    break 'search;
                }
                if u == NONE {
                    if self.nodes[v].label == Label::Inner && self.nodes[v].dual == time {
                        self.now = time;
                        self.expand(v);
                        continue 'search;
                    }
                    continue;
                }
                let b = self.root(v);
                match self.nodes[b].label {
                    Label::Free if self.from[v] == u && self.slack[v] + self.dual[v] == time => {
                        self.now = time;
                        self.inner(b, (u, v));
                        self.outer(self.root(self.mate[self.nodes[b].base]));
                        continue 'search;
                    }
                    // A pending grow event can now join two outer blossoms.
                    Label::Outer
                        if self.root(u) != b && {
                            let w = weight.weight(u, v);
                            self.dual[u] + self.dual[v] - w - w == time + time
                        } =>
                    {
                        self.now = time;
                        self.contract(u, v);
                        continue 'search;
                    }
                    _ => {}
                }
            }
            break;
        }
        self.now = self.limit;
        while let Some(b) = self.active.pop() {
            if self.nodes[b].label == Label::Outer {
                for v in self.nodes[b].vertices(&self.next) {
                    self.scanned[v] = false;
                    self.from[v] = NONE;
                }
            }
            self.release(b);
        }
        for v in self.touched.drain(..) {
            self.from[v] = NONE;
        }
        self.augment();
    }

    fn augment(&mut self) {
        let (mut u, mut v) = self.end;
        if v != NONE {
            self.rotate(self.root(v), v);
        }
        loop {
            let a = self.root(u);
            let p = self.mate[self.nodes[a].base];
            self.rotate(a, u);
            self.mate[u] = v;
            if v != NONE {
                self.mate[v] = u;
            }
            if p == NONE {
                break;
            }
            let b = self.root(p);
            (u, v) = self.nodes[b].link;
            self.rotate(b, v);
        }
    }

    fn trace(&self, mut a: usize, stop: usize, path: &mut Vec<(usize, Edge)>) {
        while a != stop {
            let u = self.nodes[a].base;
            let v = self.mate[u];
            let b = self.root(v);
            let (p, q) = self.nodes[b].link;
            path.push((a, (u, v)));
            path.push((b, (q, p)));
            a = self.root(p);
        }
    }

    fn contract(&mut self, u: usize, v: usize) {
        let mut x = self.root(u);
        let mut y = self.root(v);
        self.epoch += 1;
        let base = loop {
            if x != NONE {
                if self.seen[x] == self.epoch {
                    break x;
                }
                self.seen[x] = self.epoch;
                let p = self.mate[self.nodes[x].base];
                x = if p == NONE {
                    NONE
                } else {
                    self.root(self.nodes[self.root(p)].link.0)
                };
            }
            swap(&mut x, &mut y);
        };

        let b = self.free.pop().unwrap();
        let mut cycle = Vec::new();
        self.trace(self.root(u), base, &mut cycle);
        cycle.reverse();
        for arc in &mut cycle {
            let (s, t) = arc.1;
            *arc = (self.root(t), (t, s));
        }
        cycle.push((self.root(u), (u, v)));
        self.trace(self.root(v), base, &mut cycle);
        // Keep the largest child's group. Each other leaf at least
        // doubles its group size when its representative changes.
        let largest = cycle
            .iter()
            .max_by_key(|&&(a, _)| self.nodes[a].len)
            .unwrap()
            .0;
        let group = self.top[self.nodes[largest].base];
        let mut len = 0;
        let mut leaves = self.nodes[largest].leaves;
        for &(a, _) in &cycle {
            if self.nodes[a].label == Label::Inner {
                self.release(a);
                self.outer(a);
            }
            self.nodes[a].dual = self.nodes[a].dual + self.now;
            self.nodes[a].label = Label::Free;
            self.parent[a] = b;
            len += self.nodes[a].len;
            if a != largest {
                for w in self.nodes[a].vertices(&self.next) {
                    self.top[w] = group;
                }
                self.next[leaves.1] = self.nodes[a].leaves.0;
                leaves.1 = self.nodes[a].leaves.1;
            }
        }
        self.owner[group] = b;
        self.active.push(b);
        self.nodes[b] = Blossom {
            offset: T::from(0),
            len,
            base: self.nodes[base].base,
            dual: T::from(0) - self.now,
            label: Label::Outer,
            link: (NONE, NONE),
            leaves,
            cycle,
        };
    }

    // Choose the even alternating path from the base to the requested child.
    fn orient(&mut self, b: usize, child: usize) -> usize {
        let mut k = self.nodes[b]
            .cycle
            .iter()
            .position(|&(a, _)| a == child)
            .unwrap();
        if k % 2 == 1 {
            let cycle = &mut self.nodes[b].cycle;
            cycle[1..].reverse();
            let mut prev = cycle[0].1;
            for arc in cycle.iter_mut().rev() {
                prev = replace(&mut arc.1, (prev.1, prev.0));
            }
            k = cycle.len() - k;
        }
        k
    }

    fn rotate(&mut self, b: usize, v: usize) {
        if self.nodes[b].base == v {
            return;
        }
        let mut child = v;
        while child != b {
            let p = self.parent[child];
            let k = self.orient(p, child);
            for i in (0..k).step_by(2) {
                let (a, (u, w)) = self.nodes[p].cycle[i];
                let c = self.nodes[p].cycle[i + 1].0;
                self.rotate(a, u);
                self.rotate(c, w);
                self.mate[u] = w;
                self.mate[w] = u;
            }
            self.nodes[p].cycle.rotate_left(k);
            self.nodes[p].base = v;
            child = p;
        }
    }

    fn expand(&mut self, b: usize) {
        let delta = self.nodes[b].offset + self.now;
        self.nodes[b].dual = T::from(0);
        self.nodes[b].label = Label::Free;
        let mut pending = vec![(b, Label::Inner, self.nodes[b].link)];
        while let Some((a, label, link)) = pending.pop() {
            if label != Label::Outer
                && !self.nodes[a].cycle.is_empty()
                && self.nodes[a].dual == T::from(0)
            {
                // Each group is named by its first leaf, inherited from its
                // largest child. Only smaller children need new representatives.
                for &(x, _) in &self.nodes[a].cycle {
                    let group = self.nodes[x].leaves.0;
                    self.owner[group] = x;
                    if group != self.nodes[a].leaves.0 {
                        for v in self.nodes[x].vertices(&self.next) {
                            self.top[v] = group;
                        }
                    }
                }
                let mut first = 0;
                if label == Label::Inner {
                    let k = self.orient(a, self.root(link.1));
                    for i in (0..k).step_by(2) {
                        let (x, (u, v)) = self.nodes[a].cycle[i];
                        pending.push((x, Label::Inner, (v, u)));
                        pending.push((self.nodes[a].cycle[i + 1].0, Label::Outer, (NONE, NONE)));
                    }
                    first = k + 1;
                }
                for &(x, _) in &self.nodes[a].cycle[first..] {
                    pending.push((x, Label::Free, (NONE, NONE)));
                }
                if first != 0 {
                    pending.push((self.nodes[a].cycle[first - 1].0, Label::Inner, link));
                }
                self.nodes[a].cycle = Vec::new();
                self.free.push(a);
                continue;
            }
            if label == Label::Inner {
                self.nodes[a].offset = delta;
                self.inner(a, link);
                continue;
            }
            let mut best = (self.limit, NONE, NONE);
            for v in self.nodes[a].vertices(&self.next) {
                self.dual[v] = self.dual[v] + delta;
                if label == Label::Free && self.from[v] != NONE {
                    best = best.min((self.slack[v] + self.dual[v], self.from[v], v));
                }
            }
            if label == Label::Outer {
                self.outer(a);
            } else if best.0 < self.limit {
                Self::schedule(&mut self.events, self.now, best);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{rand, tools::Xorshift};

    fn verify(n: usize, edges: &[(usize, usize, i64)], ans: i64, matching: &[Edge]) {
        let mut w = vec![vec![0; n]; n];
        for &(u, v, c) in edges {
            w[u][v] = w[u][v].max(c);
            w[v][u] = w[v][u].max(c);
        }
        let mut dp = vec![0; 1 << n];
        for mask in 1usize..1 << n {
            let i = mask.trailing_zeros() as usize;
            let rest = mask & (mask - 1);
            let mut best = dp[rest];
            let mut m = rest;
            while m != 0 {
                let j = m.trailing_zeros() as usize;
                best = best.max(w[i][j] + dp[rest ^ (1 << j)]);
                m &= m - 1;
            }
            dp[mask] = best;
        }
        assert_eq!(ans, dp[(1 << n) - 1]);
        assert!(matching.is_sorted());
        let mut used = vec![false; n];
        let mut sum = 0;
        for &(u, v) in matching {
            assert!(u < v && !used[u] && !used[v]);
            assert!(w[u][v] > 0);
            used[u] = true;
            used[v] = true;
            sum += w[u][v];
        }
        assert_eq!(ans, sum);
    }

    fn check(n: usize, edges: &[(usize, usize, i64)], split: usize) {
        let mut gm = GeneralWeightedMatching::from_edges(n, &edges[..split]);
        gm.maximum_weight_matching();
        for &(u, v, c) in &edges[split..] {
            gm.add_edge(u, v, c);
        }
        let (ans, matching) = gm.maximum_weight_matching();
        verify(n, edges, ans, &matching);
    }

    fn restart<T, W>(n: usize, edges: &[(usize, usize, i64)]) -> (i64, Vec<Edge>)
    where
        T: Cost,
        W: Cost + From<T>,
    {
        let mut adj = vec![vec![]; n];
        for &(u, v, w) in edges {
            let w = T::try_from(i128::from(w)).ok().unwrap();
            adj[u].push((v as u32, w));
            adj[v].push((u as u32, w));
        }
        let mut start = vec![0];
        for a in &adj {
            start.push(start[start.len() - 1] + a.len());
        }
        let graph = Sparse {
            start,
            adj: adj.concat(),
        };
        let (dual, assign) = Search::<T>::sparse_assignment::<W>(&graph);
        let mut search = Search::new(dual, vec![NONE; n]);
        search.seed_cycles(&graph, assign);
        search.finish(&graph, false).unwrap()
    }

    #[test]
    fn test_general_weighted_matching() {
        check(0, &[], 0);
        check(1, &[(0, 0, i64::MAX)], 1);
        check(2, &[(0, 1, 1), (0, 0, 2), (1, 1, 3)], 3);
        check(
            3,
            &[(0, 1, MEDIUM_MAX), (1, 2, i64::MAX), (0, 2, i64::MAX)],
            1,
        );
        for w in [
            SMALL_MAX - 1,
            SMALL_MAX,
            SMALL_MAX + 1,
            MEDIUM_MAX - 1,
            MEDIUM_MAX,
            MEDIUM_MAX + 1,
            i64::MAX,
        ] {
            check(
                6,
                &[
                    (0, 1, 1),
                    (2, 3, 0),
                    (3, 4, i64::MIN),
                    (4, 5, i64::MIN + 1),
                    (1, 0, w),
                    (0, 1, 2),
                    (2, 2, i64::MAX),
                ],
                3,
            );
            check(3, &[(0, 1, w), (1, 2, w), (2, 0, w), (1, 1, w)], 3);
        }
        let bound = (i64::MAX / 4) >> 5;
        for w in [SMALL_MAX, bound, bound + 1, MEDIUM_MAX, MEDIUM_MAX + 1] {
            let mut edges = vec![
                (0, 1, w),
                (0, 2, w - 1),
                (0, 3, w - 1),
                (1, 4, w),
                (15, 1, w),
            ];
            edges.extend((4..15).map(|i| (i, i + 1, w)));
            edges.push((4, 6, 1));
            check(16, &edges, 3);
        }
        check(
            13,
            &[
                (1, 0, 1000),
                (2, 0, 1000),
                (2, 1, 1000),
                (4, 0, 477),
                (5, 3, 1000),
                (5, 4, 1000),
                (7, 6, 1000),
                (8, 3, 415),
                (8, 6, 1000),
                (8, 7, 1000),
                (9, 0, 223),
                (9, 1, 301),
                (9, 2, 361),
                (10, 5, 221),
                (10, 6, 304),
                (10, 8, 390),
                (11, 0, 40),
                (11, 2, 203),
                (11, 6, 204),
                (11, 9, 1000),
                (11, 10, 1000),
                (12, 0, 478),
                (12, 3, 419),
                (12, 6, 410),
                (12, 10, 61),
                (12, 11, 343),
            ],
            26,
        );
        let mut edges = vec![
            (3, 0, 905),
            (3, 2, 772),
            (6, 3, 943),
            (6, 5, 795),
            (7, 4, 922),
            (8, 2, 631),
            (8, 5, 678),
            (9, 5, 671),
            (11, 5, 518),
            (12, 10, 539),
            (12, 11, 764),
            (13, 5, 803),
            (14, 0, 717),
            (14, 3, 983),
            (15, 6, 781),
            (15, 12, 783),
            (16, 7, 876),
            (16, 8, 512),
            (16, 10, 954),
        ];
        for i in (0..15).step_by(3) {
            edges.extend([(i + 1, i, 1000), (i + 2, i, 1000), (i + 2, i + 1, 1000)]);
        }
        edges.push((16, 15, 1000));
        for (_, _, w) in &mut edges {
            *w *= i64::MAX / 9000;
        }
        check(17, &edges, edges.len());
        let mut rng = Xorshift::default();
        for i in 0..12000 {
            rand!(rng, n: 1..=11usize);
            let n = if i < 4 { 17 } else { n };
            let mut edges = vec![];
            let mut push = |u: usize, v: usize, w: i64| {
                let w = match i % 4 {
                    0 => w,
                    1 => w % 5 - 1,
                    2 => w * (i64::MAX / 800),
                    _ if u / 3 == v / 3 => 200,
                    _ => w,
                };
                edges.push((u, v, w));
            };
            if i % 8 < 4 {
                for u in 0..n {
                    for v in u + 1..n {
                        rand!(rng, b: 0..3usize, w: 1..=100i64);
                        if b != 0 {
                            push(u, v, w);
                        }
                    }
                }
            } else {
                for u in 0..n {
                    rand!(rng, v: 0..n, w: 1..=100i64);
                    push(u, v, w);
                }
            }
            rand!(rng, split: 0..=edges.len());
            check(n, &edges, split);
        }
    }

    #[test]
    fn test_sparse_assignment() {
        let mut rng = Xorshift::default();
        for i in 0..3000 {
            rand!(rng, n: 2..=12usize, a: [0..1i64 << 30; n]);
            let mut edges = vec![];
            for u in 0..n {
                for v in u + 1..n {
                    rand!(rng, b: 0..4usize, w: 1..=100i64);
                    if b == 0 {
                        let w = match i % 5 {
                            0 => w,
                            1 => a[u] + a[v] - (a[u] + a[v]) / 6400 * w,
                            2 => (1 << 40) - w % 2,
                            3 => w * (MEDIUM_MAX / 100),
                            _ => w * (i64::MAX / 600),
                        };
                        edges.push((u, v, w));
                    }
                }
            }
            if edges.is_empty() {
                continue;
            }
            let (ans, matching) = match i % 5 {
                0 => restart::<i32, i64>(n, &edges),
                1 | 2 => restart::<i64, i64>(n, &edges),
                3 => restart::<i64, i128>(n, &edges),
                _ => restart::<i128, i128>(n, &edges),
            };
            verify(n, &edges, ans, &matching);
        }
    }
}
