/// Returns the maximum degree `d` and a proper edge coloring with colors in `0..d`,
/// in edge order, in O(l + r + m²) time.
/// Allows parallel edges. For a general simple graph, use
/// `UndirectedEdgeListGraph::edge_coloring`, which may use one extra color.
pub fn bipartite_edge_coloring(
    l: usize,
    r: usize,
    edges: impl IntoIterator<Item = (usize, usize)>,
) -> (usize, Vec<u32>) {
    let mut degree = vec![0usize; l + r];
    let mut edges: Vec<_> = edges
        .into_iter()
        .map(|(u, v)| {
            degree[u] += 1;
            degree[l + v] += 1;
            [u as u32, (l + v) as u32]
        })
        .collect();
    let d = degree.iter().copied().max().unwrap_or(0);
    let m = edges.len();
    if d < 2 {
        return (d, vec![0; m]);
    }
    if d == 2 {
        return (d, paths(&edges, degree));
    }
    if d == 3
        && l == r
        && m == 3 * l
        && let Some(colors) = cubic(l, &edges)
    {
        return (d, colors);
    }
    // Keep the table linear by grouping low-degree vertices on the same side.
    let mut n = degree.len();
    if n * d != 2 * m {
        n = 0;
        let (left, right) = degree.split_at_mut(l);
        for part in [left, right] {
            let mut used = d;
            for x in part {
                if used + *x > d / 2 {
                    n += 1;
                    used = 0;
                }
                used += *x;
                *x = n - 1;
            }
        }
        for edge in &mut edges {
            *edge = edge.map(|x| degree[x as usize] as u32);
        }
    }
    let mut at = vec![(!0u32, 0u32); n * d];
    let mut colors = vec![0; m];
    let mut free = Palette::new(n, d);
    for (i, [u, v]) in edges.into_iter().enumerate() {
        let (mut a, mut b) = (u as usize, v as usize);
        let (mut c, mut t) = free.take(a, b, i);
        if c != t {
            // The alternating paths cannot meet: they start in opposite parts
            // with different missing colors. Recolor only the shorter one.
            let (mut p, mut q) = (a, b);
            let (mut x, mut y) = (t, c);
            loop {
                let (e, v) = at[y * n + q];
                if e == !0 {
                    break;
                }
                let (f, u) = at[x * n + p];
                if f == !0 {
                    std::mem::swap(&mut a, &mut b);
                    std::mem::swap(&mut c, &mut t);
                    break;
                }
                p = u as usize;
                q = v as usize;
                std::mem::swap(&mut x, &mut y);
            }
        }
        let mut id = i as u32;
        let mut z = b;
        at[c * n + a] = (id, b as u32);
        loop {
            colors[id as usize] = c as u32;
            let (e, w) = std::mem::replace(&mut at[c * n + z], (id, a as u32));
            if e == !0 {
                break;
            }
            at[t * n + z] = (e, w);
            a = z;
            z = w as usize;
            id = e;
            std::mem::swap(&mut c, &mut t);
        }
        if z != b {
            at[t * n + z].0 = !0;
            free.exchange(z, c, t);
        }
    }
    (d, colors)
}

struct Palette {
    words: usize,
    free: Vec<u64>,
    first: Vec<usize>,
}

impl Palette {
    fn new(n: usize, d: usize) -> Self {
        let words = d.div_ceil(64);
        let mut free = vec![!0; words * n];
        for row in free.chunks_exact_mut(words) {
            row[words - 1] >>= 64 * words - d;
        }
        Self {
            words,
            free,
            first: if words == 1 { Vec::new() } else { vec![0; n] },
        }
    }

    fn take(&mut self, a: usize, b: usize, i: usize) -> (usize, usize) {
        // Vary the choice at a conflict to spread recoloring over different colors.
        let pick = |word: u64, bit: usize| {
            if i & bit == 0 {
                word.trailing_zeros() as usize
            } else {
                63 - word.leading_zeros() as usize
            }
        };
        if self.words == 1 {
            let left = self.free[a];
            let right = self.free[b];
            let bits = left & right;
            let (c, t) = if bits != 0 {
                let c = bits.trailing_zeros() as usize;
                (c, c)
            } else {
                (pick(left, 1), pick(right, 2))
            };
            self.free[a] = left ^ (1 << c);
            self.free[b] = right ^ (1 << t);
            return (c, t);
        }
        let (x, y) = (a * self.words, b * self.words);
        let (l, r) = (self.first[a], self.first[b]);
        let mut j = l.max(r);
        while j < self.words && self.free[x + j] & self.free[y + j] == 0 {
            j += 1;
        }
        let (c, t) = if j < self.words {
            let bits = self.free[x + j] & self.free[y + j];
            let c = j * 64 + bits.trailing_zeros() as usize;
            (c, c)
        } else {
            (
                l * 64 + pick(self.free[x + l], 1),
                r * 64 + pick(self.free[y + r], 2),
            )
        };
        self.remove(a, c);
        self.remove(b, t);
        (c, t)
    }

    fn remove(&mut self, u: usize, c: usize) {
        let row = u * self.words;
        self.free[row + c / 64] ^= 1 << (c % 64);
        let j = &mut self.first[u];
        while *j < self.words && self.free[row + *j] == 0 {
            *j += 1;
        }
    }

    fn exchange(&mut self, u: usize, c: usize, t: usize) {
        if self.words == 1 {
            self.free[u] ^= (1 << c) ^ (1 << t);
        } else {
            self.free[u * self.words + t / 64] ^= 1 << (t % 64);
            self.first[u] = self.first[u].min(t / 64);
            self.remove(u, c);
        }
    }
}

// Every component is a path or an even cycle.
fn paths(edges: &[[u32; 2]], mut last: Vec<usize>) -> Vec<u32> {
    let m = edges.len();
    let mut links = vec![[m as u32; 2]; m + 1];
    last.fill(m);
    for (i, edge) in edges.iter().enumerate() {
        for side in 0..2 {
            let other = std::mem::replace(&mut last[edge[side] as usize], i);
            links[i][side] = other as u32;
            links[other][side] = i as u32;
        }
    }
    let mut colors = vec![!0; m];
    for start in 0..m {
        if colors[start] != !0 {
            continue;
        }
        colors[start] = 0;
        for mut side in [0, 1] {
            let mut i = start;
            loop {
                let j = links[i][side] as usize;
                if j == m || colors[j] != !0 {
                    break;
                }
                colors[j] = colors[i] ^ 1;
                i = j;
                side ^= 1;
            }
        }
    }
    colors
}

fn cubic(n: usize, edges: &[[u32; 2]]) -> Option<Vec<u32>> {
    let mut rows = vec![[(0u32, 0u32); 3]; n];
    for (i, &[u, v]) in edges.iter().enumerate() {
        let row = &mut rows[u as usize];
        row.rotate_left(1);
        row[2] = (v - n as u32, i as u32);
    }
    let mut matched = vec![!0u32; n];
    // The first slot holds the current match. Displaced vertices try their next edge.
    // Fall back to alternating paths if finding the matching takes too long.
    let mut remaining = edges.len() * 4;
    for start in 0..n {
        // With a parallel pair, try the third edge first.
        let [a, b, c] = rows[start];
        if a.0 == b.0 {
            rows[start].swap(1, 2);
        } else if b.0 == c.0 {
            rows[start].swap(1, 0);
        }
        let mut u = start;
        loop {
            if remaining == 0 {
                return None;
            }
            remaining -= 1;
            let row = &mut rows[u];
            row.rotate_left(1);
            if (matched[row[0].0 as usize] != !0) & (matched[row[1].0 as usize] == !0) {
                row.swap(0, 1);
            }
            let v = row[0].0 as usize;
            let old = std::mem::replace(&mut matched[v], u as u32);
            if old == !0 {
                break;
            }
            u = old as usize;
        }
    }
    let mut colors = vec![0; edges.len()];
    // The other two edges form even cycles. XOR pairs their slots at the right end.
    matched.fill(0);
    for (i, row) in rows.iter().enumerate() {
        matched[row[1].0 as usize] ^= 2 * i as u32;
        matched[row[2].0 as usize] ^= 2 * i as u32 + 1;
    }
    for i in 0..n {
        if colors[rows[i][1].1 as usize] != 0 {
            continue;
        }
        let mut pos = 2 * i;
        loop {
            let row = &rows[pos >> 1];
            colors[row[1 + (pos & 1)].1 as usize] = 1;
            let (v, id) = row[2 - (pos & 1)];
            colors[id as usize] = 2;
            pos ^= matched[v as usize] as usize ^ 1;
            if pos == 2 * i {
                break;
            }
        }
    }
    Some(colors)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::{Xorshift, testutil::exhaustive_sequences};

    fn check(l: usize, r: usize, edges: &[(usize, usize)]) {
        let (d, colors) = bipartite_edge_coloring(l, r, edges.iter().copied());
        assert_eq!(colors.len(), edges.len());
        let mut degree = vec![0; l + r];
        let mut seen = vec![false; (l + r) * d];
        for (&(u, v), c) in edges.iter().zip(colors) {
            let c = c as usize;
            assert!(c < d);
            for x in [u, l + v] {
                degree[x] += 1;
                assert!(!std::mem::replace(&mut seen[x * d + c], true));
            }
        }
        assert_eq!(d, degree.into_iter().max().unwrap_or(0));
    }

    #[test]
    fn coloring() {
        for n in 0usize..=4 {
            let range = if n <= 3 { 0..4 } else { 0..2 };
            let mut edges = Vec::new();
            for counts in exhaustive_sequences(range, n * n..=n * n) {
                edges.clear();
                for (i, c) in counts.into_iter().enumerate() {
                    edges.resize(edges.len() + c, (i / n, i % n));
                }
                check(n, n, &edges);
            }
        }
        // Repeated displacements exhaust the matching budget on this cubic graph.
        let neighbors = [
            [7, 13, 9],
            [13, 13, 14],
            [5, 5, 10],
            [11, 11, 0],
            [9, 9, 17],
            [1, 0, 0],
            [10, 15, 10],
            [14, 14, 11],
            [2, 8, 8],
            [7, 3, 7],
            [3, 17, 8],
            [17, 5, 3],
            [1, 16, 16],
            [12, 12, 4],
            [2, 16, 2],
            [4, 15, 6],
            [4, 15, 6],
            [12, 1, 6],
        ];
        let edges: Vec<_> = neighbors
            .into_iter()
            .enumerate()
            .flat_map(|(u, row)| row.map(|v| (u, v)))
            .collect();
        check(neighbors.len(), neighbors.len(), &edges);
        let mut rng = Xorshift::default();
        for n in (1usize..=16).chain([20, 64, 128]) {
            let mut permutation: Vec<_> = (0..n).collect();
            for d in (0usize..=16).chain([20, 63, 64, 65, 129]) {
                for _ in 0..10 {
                    let mut edges = Vec::new();
                    for _ in 0..d {
                        rng.shuffle(&mut permutation);
                        edges.extend(permutation.iter().copied().enumerate());
                    }
                    rng.shuffle(&mut edges);
                    check(n, n, &edges);
                }
                let edges: Vec<_> = (0..n)
                    .flat_map(|v| std::iter::repeat_n((v, v), d))
                    .collect();
                check(n, n, &edges);
            }
        }
        for l in 0usize..=40 {
            for r in 0usize..=40 {
                if l == 0 || r == 0 {
                    check(l, r, &[]);
                    continue;
                }
                for m in [1, l + r, 10 * (l + r)] {
                    let edges: Vec<_> = rng.random_iter((0..l, 0..r)).take(m).collect();
                    check(l, r, &edges);
                }
            }
        }
    }
}
