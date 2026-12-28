use super::prefetch_block;
use std::{
    hash::{BuildHasher, RandomState},
    num::NonZeroU32,
};

/// Maintains a minimum spanning forest under edge insertions in O(n) space.
/// Equal weights favor earlier edges. An insertion takes O(n) time in the
/// worst case. Vertex priorities are randomized to avoid long ordered chains.
///
/// Use `UnionFind` for connectivity alone, `minimum_spanning_tree` for a static
/// graph, or `LinkCutTree` for dynamic path queries and explicit cuts.
#[derive(Clone, Debug)]
pub struct IncrementalMinimumSpanningForest<T> {
    links: Vec<Option<Link<T>>>,
    multiplier: u32,
    salt: u32,
    inserted: u32,
    components: usize,
    // Once connected, the largest forest key never grows, so an old maximum
    // still rejects heavier edges.
    bound: Option<(T, u32)>,
    refresh: usize,
}

impl<T> IncrementalMinimumSpanningForest<T> {
    pub fn new(n: usize) -> Self {
        let mut links = Vec::new();
        let size = n.next_power_of_two();
        links.resize_with(size, || None);
        let mask = (size - 1) as u32;
        Self {
            links,
            multiplier: (0x9e37_79b9u32 >> mask.max(1).leading_zeros()) | 1,
            salt: RandomState::new().hash_one(0u32) as u32,
            inserted: 0,
            components: n,
            bound: None,
            refresh: 0,
        }
    }

    /// Current forest edges as (insertion index, weight), in arbitrary order.
    pub fn edges(&self) -> impl Iterator<Item = (usize, &T)> {
        self.links
            .iter()
            .flatten()
            .map(|link| (link.key.1 as usize, &link.key.0))
    }

    /// Returns the excluded edge (zero-based insertion index, weight), possibly
    /// the new edge itself, or `None` if two components have been joined.
    pub fn add_edge(&mut self, u: usize, v: usize, weight: T) -> Option<(usize, T)>
    where
        T: Clone + Ord,
    {
        self.insert(self.index(u), self.index(v), weight)
    }

    /// Calls `visit` with each result of `add_edge` in order. Reads ahead to
    /// prefetch endpoints, so use `add_edge` for dependent updates.
    pub fn add_edges(
        &mut self,
        edges: impl IntoIterator<Item = (usize, usize, T)>,
        mut visit: impl FnMut(Option<(usize, T)>),
    ) where
        T: Clone + Ord,
    {
        const WINDOW: usize = 8;
        let mut pending = [const { None }; WINDOW];
        let mut pos = 0;
        for (u, v, w) in edges {
            let (a, b) = (self.index(u), self.index(v));
            prefetch_block(&self.links[a as usize]);
            prefetch_block(&self.links[b as usize]);
            if let Some((x, y, c)) = pending[pos].replace((a, b, w)) {
                visit(self.insert(x, y, c));
            }
            pos = (pos + 1) % WINDOW;
        }
        let (head, tail) = pending.split_at_mut(pos);
        for (x, y, w) in tail.iter_mut().chain(head).filter_map(Option::take) {
            visit(self.insert(x, y, w));
        }
    }

    // XOR and odd multiplication permute the slots modulo a power of two.
    fn index(&self, v: usize) -> u32 {
        (v as u32 ^ self.salt).wrapping_mul(self.multiplier) & (self.links.len() - 1) as u32
    }

    fn insert(&mut self, mut u: u32, mut v: u32, weight: T) -> Option<(usize, T)>
    where
        T: Clone + Ord,
    {
        let mut key = (weight, self.inserted);
        self.inserted += 1;
        if self.components == 1 {
            if self.refresh == 0 {
                self.refresh = self.links.len();
                self.bound = self.links.iter().flatten().map(|e| &e.key).max().cloned();
            }
            self.refresh -= 1;
            if self.bound.as_ref().is_some_and(|bound| *bound < key) {
                return Some((key.1 as usize, key.0));
            }
        }
        // Parents have higher priority. At the lower endpoint of a two-edge
        // path, keep the lighter edge and move the heavier one to connect the
        // other endpoints. This preserves connectivity at every key threshold.
        while u != v {
            let x = u.min(v) as usize;
            v = u.max(v);
            let Some(old) = &self.links[x] else {
                self.links[x] = Some(Link {
                    parent: NonZeroU32::new(v).unwrap(),
                    key,
                });
                self.components -= 1;
                return None;
            };
            u = old.parent.get();
            if old.key < key {
                // The same rule lets us bypass a lighter parent edge.
                if let Some(next) = &self.links[u as usize]
                    && next.key < old.key
                {
                    u = next.parent.get();
                    self.links[x].as_mut().unwrap().parent = next.parent;
                }
            } else {
                let edge = self.links[x].as_mut().unwrap();
                edge.parent = NonZeroU32::new(v).unwrap();
                std::mem::swap(&mut edge.key, &mut key);
            }
        }
        Some((key.1 as usize, key.0))
    }
}

#[derive(Clone, Debug)]
struct Link<T> {
    parent: NonZeroU32,
    key: (T, u32),
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::Xorshift;

    fn check(n: usize, edges: &[(usize, usize, i64)]) {
        let mut forest = IncrementalMinimumSpanningForest::new(n);
        let mut changes = Vec::new();
        let mut selected = Vec::new();
        for (i, &(u, v, w)) in edges.iter().enumerate() {
            let mut order: Vec<_> = (0..=i).collect();
            order.sort_unstable_by_key(|&j| (edges[j].2, j));
            let mut group: Vec<_> = (0..n).collect();
            let mut keep = vec![false; i + 1];
            for id in order {
                let (x, y, _) = edges[id];
                let (a, b) = (group[x], group[y]);
                if a != b {
                    keep[id] = true;
                    for c in &mut group {
                        if *c == a {
                            *c = b;
                        }
                    }
                }
            }
            selected.push((i, w));
            let removed = selected.iter().find(|&&(id, _)| !keep[id]).copied();
            assert_eq!(forest.add_edge(u, v, w), removed);
            changes.push(removed);
            selected.retain(|&(id, _)| keep[id]);
            let mut actual: Vec<_> = forest.edges().map(|(id, &w)| (id, w)).collect();
            actual.sort_unstable();
            assert_eq!(actual, selected);
        }

        let mut batch = IncrementalMinimumSpanningForest::new(n);
        let mut results = Vec::new();
        let (left, right) = edges.split_at(edges.len() / 2);
        for part in [left, right] {
            batch.add_edges(part.iter().copied(), |e| results.push(e));
        }
        assert_eq!(results, changes);
        let mut actual: Vec<_> = batch.edges().map(|(id, &w)| (id, w)).collect();
        actual.sort_unstable();
        assert_eq!(actual, selected);
    }

    #[test]
    fn incremental_minimum_spanning_forest() {
        check(0, &[]);
        check(
            4,
            &[
                (0, 1, i64::MAX),
                (1, 0, i64::MAX),
                (1, 0, i64::MIN),
                (2, 2, 0),
            ],
        );
        let mut rng = Xorshift::default();
        for n in 1..=64 {
            let mut edges: Vec<_> = (0..2 * n)
                .map(|i| (i % n, (i + 1) % n, -(i as i64)))
                .collect();
            check(n, &edges);
            for _ in 0..4 {
                for e in &mut edges {
                    *e = (rng.random(0..n), rng.random(0..n), rng.random(-4..=4));
                }
                check(n, &edges);
            }
        }
    }
}
