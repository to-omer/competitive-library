use super::UndirectedEdgeListGraph;
use std::ops::{Mul, Sub};

impl UndirectedEdgeListGraph {
    /// Returns the n + 1 coefficients of the chromatic polynomial in ascending order.
    /// They are all zero for a graph with a loop. Parallel edges are allowed.
    /// At most 25 vertices are supported. The memory grows as O(n 2^n) in the worst case.
    pub fn chromatic_polynomial<T>(&self) -> Vec<T>
    where
        T: Copy + From<u64> + Mul<Output = T> + Sub<Output = T>,
    {
        let n = self.vertices_size();
        let mut adj = [0u32; 25];
        for &(u, v) in self.edges() {
            if u == v {
                return vec![T::from(0); n + 1];
            }
            adj[u] |= 1 << v;
            adj[v] |= 1 << u;
        }
        // Use the same pivot order in every subproblem to increase reuse of complements.
        let mut order: Vec<_> = (0..n).collect();
        let mut remaining = (1u32 << n) - 1;
        for i in (0..n).rev() {
            let j = (0..=i)
                .max_by_key(|&j| (adj[order[j]] & remaining).count_ones())
                .unwrap();
            order.swap(i, j);
            remaining ^= 1 << order[i];
        }
        let mut dp = Partitions {
            adj: [0; 25],
            offset: vec![0; 1 << n],
            values: vec![1],
        };
        for (i, &u) in order.iter().enumerate() {
            for (j, &v) in order.iter().enumerate() {
                dp.adj[i] |= (adj[u] >> v & 1) << j;
            }
        }
        let begin = dp.solve((1 << n) - 1);
        let counts = &dp.values[begin..];
        // These are the coefficients in the falling factorial basis.
        let mut coeff = vec![T::from(0); n + 1];
        coeff[0] = T::from(counts[n]);
        for i in (0..n).rev() {
            let x = T::from(i as u64);
            for j in (1..=n - i).rev() {
                coeff[j] = coeff[j - 1] - x * coeff[j];
            }
            coeff[0] = T::from(counts[i]) - x * coeff[0];
        }
        coeff
    }
}

struct Partitions {
    adj: [u32; 25],
    offset: Vec<u32>,
    // Every entry counts partitions of a subset, bounded by Bell(25) < 2^63.
    values: Vec<u64>,
}

impl Partitions {
    fn solve(&mut self, set: u32) -> usize {
        let cached = self.offset[set as usize];
        if cached != 0 || set == 0 {
            return cached as usize;
        }
        let size = set.count_ones() as usize;
        let mut counts = [0; 26];
        let mut remaining = set;
        while remaining != 0 {
            let v = remaining.trailing_zeros() as usize;
            remaining &= remaining - 1;
            let neighbors = self.adj[v] & set;
            let d = neighbors.count_ones();
            let mut check = neighbors;
            while check != 0 {
                let u = check.trailing_zeros() as usize;
                check &= check - 1;
                if check & !self.adj[u] != 0 {
                    break;
                }
            }
            if check == 0 {
                // A simplicial vertex can join any class except the d neighbor classes.
                let start = self.solve(set ^ (1 << v));
                let prev = &self.values[start..start + size];
                for k in d as usize + 1..size {
                    counts[k] = prev[k - 1] + prev[k] * (k as u64 - d as u64);
                }
                counts[size] = 1;
                break;
            }
        }
        if counts[size] == 0 {
            let pivot = set.ilog2() as usize;
            let rest = set ^ (1 << pivot);
            self.add_classes(rest, rest & !self.adj[pivot], &mut counts);
        }
        let start = self.values.len();
        self.offset[set as usize] = start as u32;
        self.values.extend_from_slice(&counts[..=size]);
        start
    }

    // Enumerate the independent class containing the pivot. Its complement is `rest`.
    fn add_classes(&mut self, rest: u32, mut candidates: u32, counts: &mut [u64; 26]) {
        let start = self.solve(rest);
        let len = rest.count_ones() as usize + 1;
        for (dst, &src) in counts[1..].iter_mut().zip(&self.values[start..start + len]) {
            *dst += src;
        }
        while candidates != 0 {
            let v = candidates.trailing_zeros() as usize;
            candidates &= candidates - 1;
            self.add_classes(rest ^ (1 << v), candidates & !self.adj[v], counts);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::testutil::{exhaustive_sequences, simple_graphs};

    #[test]
    fn colorings() {
        for n in 0..=6 {
            let pairs: Vec<_> = (0..n).flat_map(|v| (0..v).map(move |u| (u, v))).collect();
            // proper[k][mask] counts the colorings with k colors that separate the pairs in mask.
            let proper: Vec<_> = (0..=n)
                .map(|k| {
                    let mut count = vec![0; 1 << pairs.len()];
                    for color in exhaustive_sequences(0..k, n..=n) {
                        let mask = pairs
                            .iter()
                            .enumerate()
                            .filter(|&(_, &(u, v))| color[u] != color[v])
                            .fold(0usize, |mask, (i, _)| mask | 1 << i);
                        count[mask] += 1;
                    }
                    for i in 0..pairs.len() {
                        for mask in 0..count.len() {
                            if mask >> i & 1 == 0 {
                                count[mask] += count[mask | 1 << i];
                            }
                        }
                    }
                    count
                })
                .collect();
            for (mask, mut edges) in simple_graphs(n).enumerate() {
                if let Some(&(u, v)) = edges.first() {
                    edges.push((v, u));
                }
                let p =
                    UndirectedEdgeListGraph::from_edges(n, edges).chromatic_polynomial::<i128>();
                assert_eq!(p.len(), n + 1);
                for (k, count) in proper.iter().enumerate() {
                    let value = p.iter().rev().fold(0, |val, &x| val * k as i128 + x);
                    assert_eq!(value, count[mask]);
                }
            }
        }
        assert_eq!(
            UndirectedEdgeListGraph::from_edges(3, [(2, 2)]).chromatic_polynomial::<i128>(),
            [0; 4]
        );
        let p = UndirectedEdgeListGraph::new(25).chromatic_polynomial::<i128>();
        assert_eq!(p[25], 1);
        assert_eq!(p[..25], [0; 25]);
    }
}
