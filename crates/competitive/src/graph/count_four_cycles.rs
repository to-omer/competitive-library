use super::UndirectedEdgeListGraph;

impl UndirectedEdgeListGraph {
    /// Returns the numbers of triangles and four-cycles of a simple undirected graph
    /// in O(n + m sqrt(m)) time. Faster than summing [`Self::count_four_cycles_per_edge`].
    pub fn count_triangles_and_four_cycles(&self) -> (u64, u64) {
        let n = self.vertices_size();
        let graph = OrderedGraph::new::<false>(self);
        if graph.is_dense() {
            return graph.dense_totals();
        }
        let OrderedGraph {
            start,
            lower: mut end,
            to,
            ..
        } = graph;
        let mut count = vec![0u32; n];
        let mut triangles = 0;
        let mut squares = 0;
        for u in 0..n {
            let row = &to[start[u]..end[u]];
            for &v in row {
                let v = v as usize;
                for &w in &to[start[v]..end[v]] {
                    let x = &mut count[w as usize];
                    squares += u64::from(*x);
                    *x += 1;
                }
            }
            for &v in row {
                triangles += u64::from(count[v as usize]);
            }
            for &v in row {
                let v = v as usize;
                for &w in &to[start[v]..end[v]] {
                    count[w as usize] = 0;
                }
                end[v] += 1;
            }
        }
        (triangles / 2, squares)
    }

    /// Returns the number of four-cycles through each edge in O(n + m sqrt(m)) time.
    /// Parallel edges form distinct cycles. Loops are on no cycle.
    pub fn count_four_cycles_per_edge(&self) -> Vec<u64> {
        let graph = OrderedGraph::new::<true>(self);
        // A loop or a parallel edge leaves an unused entry with multiplicity zero.
        let answer = if graph.is_dense() && graph.mult.iter().all(|&m| m == 1) {
            graph.dense_counts()
        } else {
            graph.sparse_counts()
        };
        graph
            .positions
            .iter()
            .map(|&[a, b]| answer[a as usize] + answer[b as usize])
            .collect()
    }
}

struct OrderedGraph {
    start: Vec<usize>,
    lower: Vec<usize>,
    to: Vec<u32>,
    mult: Vec<u32>,
    positions: Vec<[u32; 2]>,
    heavy: usize,
}

impl OrderedGraph {
    // Orient by degree, then insert both arcs in order of the higher endpoint.
    // At step u, the active prefix of each earlier row has exactly the neighbors below u.
    fn new<const PER_EDGE: bool>(graph: &UndirectedEdgeListGraph) -> Self {
        let n = graph.vertices_size();
        let m = graph.edges_size();
        let mut degree = vec![0usize; n];
        for &(u, v) in graph.edges() {
            degree[u] += 1;
            degree[v] += 1;
        }
        let mut bucket = vec![0; degree.iter().copied().max().unwrap_or(0) + 1];
        for &d in &degree {
            bucket[d] += 1;
        }
        for i in 1..bucket.len() {
            bucket[i] += bucket[i - 1];
        }
        let mut start = vec![0; n + 1];
        for d in &mut degree {
            bucket[*d] -= 1;
            let rank = bucket[*d];
            start[rank + 1] = *d;
            *d = rank;
        }
        let heavy = if PER_EDGE {
            let limit = m.isqrt().max(1);
            start[1..].partition_point(|&d| d < limit)
        } else {
            n
        };
        let rank = degree;
        for u in 0..n {
            start[u + 1] += start[u];
        }
        let mut arcs = vec![(0u32, 0u32); 2 * m];
        let mut lower = start.clone();
        for (id, &(a, b)) in graph.edges().enumerate() {
            let a = rank[a];
            let b = rank[b];
            if a != b {
                let u = a.max(b);
                arcs[lower[u]] = (a.min(b) as u32, id as u32);
                lower[u] += 1;
            }
        }
        // The last entry stands for loops.
        let mut to = vec![0; 2 * m + 1];
        let mut mult = if PER_EDGE { vec![0; 2 * m] } else { Vec::new() };
        let mut positions = if PER_EDGE {
            vec![[2 * m as u32; 2]; m]
        } else {
            Vec::new()
        };
        let mut end = start.clone();
        let mut last = if PER_EDGE { vec![0; n] } else { Vec::new() };
        for u in 0..n {
            if u >= heavy {
                let mut mid = start[u];
                for i in start[u]..lower[u] {
                    if (arcs[i].0 as usize) < heavy {
                        arcs.swap(mid, i);
                        mid += 1;
                    }
                }
            }
            for &(v, id) in &arcs[start[u]..lower[u]] {
                let v = v as usize;
                if PER_EDGE && end[v] > start[v] && to[end[v] - 1] == u as u32 {
                    let i = last[v];
                    mult[i] += 1;
                    mult[end[v] - 1] += 1;
                    positions[id as usize] = [i as u32, (end[v] - 1) as u32];
                    continue;
                }
                let i = end[u];
                let j = end[v];
                to[i] = v as u32;
                to[j] = u as u32;
                if PER_EDGE {
                    last[v] = i;
                    mult[i] = 1;
                    mult[j] = 1;
                    positions[id as usize] = [i as u32, j as u32];
                }
                end[u] += 1;
                end[v] += 1;
            }
            lower[u] = end[u];
        }
        Self {
            start,
            lower,
            to,
            mult,
            positions,
            heavy,
        }
    }

    fn sparse_counts(&self) -> Vec<u64> {
        let n = self.lower.len() - 1;
        let first = self.heavy;
        let h = n - first;
        let mut end = self.lower.clone();
        let mut matrix = vec![0u32; h * h];
        let mut extra = vec![0u64; h * h];
        // The O(sqrt(m)) heavy vertices occupy a suffix. Only light neighbors
        // stay in their lists; a dense prefix of each matrix row replaces the rest.
        for (u, limit) in end.iter_mut().enumerate().take(n).skip(first) {
            let start = self.start[u];
            *limit = start + self.to[start..*limit].partition_point(|&v| (v as usize) < first);
            for i in *limit..self.lower[u] {
                let v = self.to[i] as usize;
                matrix[(u - first) * h + v - first] = self.mult[i];
                matrix[(v - first) * h + u - first] = self.mult[i];
            }
        }
        let mut count = vec![0u64; n];
        let mut answer = vec![0; self.to.len()];
        for u in 0..n {
            let row = self.start[u]..self.lower[u];
            for i in row.clone() {
                let v = self.to[i] as usize;
                let a = u64::from(self.mult[i]);
                let r = self.start[v]..end[v];
                for (&w, &b) in self.to[r.clone()].iter().zip(&self.mult[r]) {
                    count[w as usize] += a * u64::from(b);
                }
                if v >= first {
                    let l = (v - first) * h;
                    for (c, &b) in count[first..u].iter_mut().zip(&matrix[l..l + (u - first)]) {
                        *c += a * u64::from(b);
                    }
                }
            }
            for i in row.clone() {
                let v = self.to[i] as usize;
                let a = u64::from(self.mult[i]);
                let mut sum = 0;
                let r = self.start[v]..end[v];
                for ((&w, &b), value) in self.to[r.clone()]
                    .iter()
                    .zip(&self.mult[r.clone()])
                    .zip(&mut answer[r])
                {
                    let b = u64::from(b);
                    let partners = count[w as usize] - a * b;
                    sum += b * partners;
                    *value += a * partners;
                }
                if v >= first {
                    let l = (v - first) * h;
                    let r = l..l + (u - first);
                    // Entries for absent edges are never read back.
                    for ((&c, &b), value) in count[first..u]
                        .iter()
                        .zip(&matrix[r.clone()])
                        .zip(&mut extra[r])
                    {
                        let b = u64::from(b);
                        let partners = c - a * b;
                        sum += b * partners;
                        *value += a * partners;
                    }
                }
                answer[i] += sum;
            }
            for i in row {
                let v = self.to[i] as usize;
                for &w in &self.to[self.start[v]..end[v]] {
                    count[w as usize] = 0;
                }
                if v < first {
                    end[v] += 1;
                }
            }
            if u >= first {
                count[first..u].fill(0);
            }
        }
        for u in first..n {
            let r = end[u]..self.lower[u];
            for (&v, value) in self.to[r.clone()].iter().zip(&mut answer[r]) {
                let v = v as usize;
                *value += extra[(u - first) * h + v - first] + extra[(v - first) * h + u - first];
            }
        }
        answer
    }

    fn isolated(&self) -> usize {
        self.start.partition_point(|&x| x == 0) - 1
    }

    fn is_dense(&self) -> bool {
        let n = self.lower.len() - 1 - self.isolated();
        let m = self.to.len() / 2;
        let limit = if m < 1 << 16 { 17 } else { 20 };
        n > 0 && n <= u16::MAX as usize && n * n <= limit * m
    }

    fn dense_rows(&self) -> (usize, Vec<u64>) {
        let first = self.isolated();
        let n = self.lower.len() - 1 - first;
        let words = n.div_ceil(64);
        let mut bits = vec![0; words * n];
        for (u, row) in bits.chunks_exact_mut(words).enumerate() {
            for &v in &self.to[self.start[first + u]..self.start[first + u + 1]] {
                let v = v as usize - first;
                row[v / 64] |= 1 << (v % 64);
            }
        }
        (words, bits)
    }

    fn dense_totals(&self) -> (u64, u64) {
        #[cfg(target_arch = "x86_64")]
        if is_x86_feature_detected!("avx2") && is_x86_feature_detected!("popcnt") {
            // SAFETY: AVX2 and POPCNT are available.
            return unsafe { self.dense_totals_avx2() };
        }
        self.dense_totals_inner()
    }

    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2,popcnt")]
    fn dense_totals_avx2(&self) -> (u64, u64) {
        self.dense_totals_inner()
    }

    #[inline(always)]
    fn dense_totals_inner(&self) -> (u64, u64) {
        let (words, bits) = self.dense_rows();
        let mut triangles = 0;
        let mut squares = 0;
        for (u, row) in bits.chunks_exact(words).enumerate() {
            for (v, other) in bits.chunks_exact(words).enumerate().take(u) {
                let common = common_neighbors(row, other);
                squares += u64::from(common) * u64::from(common.max(1) - 1);
                if row[v / 64] >> (v % 64) & 1 != 0 {
                    triangles += u64::from(common);
                }
            }
        }
        (triangles / 3, squares / 4)
    }

    fn dense_counts(&self) -> Vec<u64> {
        #[cfg(target_arch = "x86_64")]
        if is_x86_feature_detected!("avx2") && is_x86_feature_detected!("popcnt") {
            // SAFETY: AVX2 and POPCNT are available.
            return unsafe { self.dense_counts_avx2() };
        }
        self.dense_counts_inner()
    }

    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2,popcnt")]
    fn dense_counts_avx2(&self) -> Vec<u64> {
        self.dense_counts_inner()
    }

    #[inline(always)]
    fn dense_counts_inner(&self) -> Vec<u64> {
        let first = self.isolated();
        let (words, bits) = self.dense_rows();
        let n = bits.len() / words;
        let degree: Vec<_> = self.start[first..]
            .windows(2)
            .map(|w| (w[1] - w[0]) as u32)
            .collect();
        // Since n < 2^16, the numbers of common neighbors and length-three walks fit in u16 and u32.
        let mut common = vec![0u16; n * n];
        let mut total = vec![0u32; n];
        for u in 0..n {
            let row = &bits[u * words..(u + 1) * words];
            for v in 0..=u {
                let count = common_neighbors(&bits[v * words..(v + 1) * words], row);
                common[u * n + v] = count as u16;
                common[v * n + u] = count as u16;
            }
        }
        for (sum, row) in total.iter_mut().zip(common.chunks_exact(n)) {
            *sum = row.iter().map(|&x| u32::from(x)).sum();
        }
        let mut answer = vec![0; self.to.len()];
        let mut sums = vec![0u32; n];
        for u in 0..n {
            let complement = degree[u] as usize > n / 2;
            let sums = &mut sums[..u];
            sums.fill(0);
            for v in 0..n {
                let adjacent = bits[u * words + v / 64] >> (v % 64) & 1 != 0;
                if adjacent != complement {
                    for (sum, &count) in sums.iter_mut().zip(&common[v * n..v * n + u]) {
                        *sum += u32::from(count);
                    }
                }
            }
            let r = self.start[first + u]..self.lower[first + u];
            for (&to, value) in self.to[r.clone()].iter().zip(&mut answer[r]) {
                let v = to as usize - first;
                let walks = if complement {
                    total[v] - sums[v]
                } else {
                    sums[v]
                };
                // Remove length-three walks that revisit u or v, restoring the overlap.
                *value = u64::from(walks + 1 - degree[u] - degree[v]);
            }
        }
        answer
    }
}

#[inline(always)]
fn common_neighbors(a: &[u64], b: &[u64]) -> u32 {
    a.iter().zip(b).map(|(a, b)| (a & b).count_ones()).sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::{Xorshift, testutil::simple_graphs};
    use std::iter::repeat_n;

    #[test]
    fn count_four_cycles() {
        let mut rng = Xorshift::default();
        let small = (0..=6).flat_map(|n| simple_graphs(n).map(move |edges| (n, edges)));
        // The dense path packs neighbors into words of 64 bits.
        let large: Vec<_> = (0..16)
            .flat_map(|i| {
                let n = if i % 2 == 0 {
                    rng.random(7..=62)
                } else {
                    64 + i / 2
                };
                let full = n * (n - 1) / 2;
                [n, 2 * n, n * n / 10, n * n / 4, full].map(|m| {
                    let mut edges: Vec<_> =
                        (0..n).flat_map(|v| (0..v).map(move |u| (u, v))).collect();
                    rng.shuffle(&mut edges);
                    edges.truncate(m);
                    (n, edges)
                })
            })
            .collect();
        for (n, mut edges) in small.chain(large) {
            let simple = rng.gen_bool(0.5);
            if !simple {
                for i in 0..edges.len() {
                    let (a, b) = edges[i];
                    edges.extend(repeat_n((b, a), rng.random(0..=2)));
                }
            }
            if n > 0 && !simple && rng.gen_bool(0.5) {
                let u = rng.random(0..n);
                edges.push((u, u));
            }
            rng.shuffle(&mut edges);
            let mut mult = vec![vec![0; n]; n];
            for &(u, v) in &edges {
                if u != v {
                    mult[u][v] += 1;
                    mult[v][u] += 1;
                }
            }
            let mut paths = vec![vec![0; n]; n];
            for (row, mult_row) in paths.iter_mut().zip(&mult) {
                for (&a, next) in mult_row.iter().zip(&mult).filter(|x| *x.0 != 0) {
                    for (path, &b) in row.iter_mut().zip(next) {
                        *path += a * b;
                    }
                }
            }
            let graph = UndirectedEdgeListGraph::from_edges(n, edges);
            let result = graph.count_four_cycles_per_edge();
            assert_eq!(result.len(), graph.edges_size());
            let mut triangles = 0;
            let mut squares = 0;
            for (&(u, v), x) in graph.edges().zip(result) {
                triangles += (0..n).filter(|&a| mult[u][a] * mult[a][v] != 0).count() as u64;
                let expected = (0..n)
                    .filter(|&b| b != u)
                    .map(|b| (paths[u][b] - mult[u][v] * mult[v][b]) * mult[b][v])
                    .sum();
                assert_eq!(x, if u == v { 0 } else { expected });
                squares += x;
            }
            if simple {
                assert_eq!(
                    graph.count_triangles_and_four_cycles(),
                    (triangles / 3, squares / 4)
                );
            }
        }
    }
}
