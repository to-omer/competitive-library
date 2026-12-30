use super::{AdditiveOperation, BinaryIndexedTree, HeavyLightDecomposition, RootedTree, Zero};
use std::ops::{Add, Div, Sub};

/// Centroid under nonnegative integer weight increments. For a single
/// unweighted centroid use `RootedTree::centroid`.
#[derive(Clone, Debug)]
pub struct IncrementalCentroid<T>
where
    T: Clone + Zero + Add<Output = T>,
{
    tree: HeavyLightDecomposition,
    weights: BinaryIndexedTree<AdditiveOperation<T>>,
    total: T,
    centroid: usize,
}

impl<E> RootedTree<E> {
    /// Starts with zero weight at every vertex and the root as centroid.
    pub fn incremental_centroid<T>(&self) -> IncrementalCentroid<T>
    where
        T: Clone + Zero + Add<Output = T>,
    {
        IncrementalCentroid {
            tree: self.hld(),
            weights: BinaryIndexedTree::new(self.vertices_size()),
            total: T::zero(),
            centroid: self.root(),
        }
    }
}

impl RootedTree<u32> {
    /// Minimum over all vertices of the sum of distances to each successive prefix of
    /// `vertices`, counting repetitions. `weight` maps edge indices to nonnegative values.
    pub fn prefix_min_distance_sums<T>(
        &self,
        weight: impl Fn(usize) -> T,
        vertices: impl IntoIterator<Item = usize>,
    ) -> impl Iterator<Item = T>
    where
        T: Copy + Zero + Add<Output = T> + Sub<Output = T>,
    {
        let depth = self.weighted_depths::<AdditiveOperation<T>>(weight);
        let mut center = self.incremental_centroid();
        let mut sum = T::zero();
        vertices.into_iter().map(move |v| {
            // A unit increment moves the centroid only across edges with
            // equal weight on both sides before the increment.
            let c = center.add(v, 1usize);
            let d = depth[center.tree.lca(c, v)];
            sum = sum + (depth[v] - d) + (depth[c] - d);
            sum
        })
    }
}

impl<T> IncrementalCentroid<T>
where
    T: Clone + Zero + Add<Output = T>,
{
    pub fn centroid(&self) -> usize {
        self.centroid
    }

    /// Adds `weight` at `v` and returns a centroid. Takes O(log n) for a
    /// unit increment and O(log² n) for an arbitrary nonnegative increment.
    pub fn add(&mut self, v: usize, weight: T) -> usize
    where
        T: Copy + Ord + Sub<Output = T> + Div<Output = T> + From<u8>,
    {
        let tree = &self.tree;
        self.weights.update(tree.index(v), weight);
        let old_half = self.total / T::from(2);
        self.total = self.total + weight;
        let half = self.total / T::from(2);
        let c = self.centroid;
        if old_half + weight <= half || c == v {
            return c;
        }
        // Only the component toward v can become too heavy. The edges
        // with more than half the weight ahead form a prefix of c..v.
        let cut = |k| {
            let u = tree.jump(c, v, k).unwrap();
            let up = tree.is_ancestor(u, c);
            let child = if up {
                tree.jump(c, v, k - 1).unwrap()
            } else {
                u
            };
            let r = tree.subtree_range(child);
            let l = self.weights.accumulate0(r.start);
            let h = self.weights.accumulate0(r.end);
            let ahead = if up { self.total - (h - l) } else { h - l };
            (u, ahead, up, l, h)
        };
        let (first, ahead, up, l, h) = cut(1);
        if ahead <= half {
            return c;
        }
        if ahead - half == T::from(1) {
            // We can move exactly as far as all positive vertices in this
            // component agree. Its cyclic DFS extremes determine their LCA
            // when rooted at c. The parent side wraps around the DFS order.
            let (start, end) = if up {
                (
                    if h == self.total { T::zero() } else { h },
                    if l == T::zero() { self.total } else { l },
                )
            } else {
                (l, h)
            };
            let x = tree.vertex(self.weights.partition_point_acc(|&w| w <= start));
            let y = tree.vertex(self.weights.partition_point_acc(|&w| w < end));
            self.centroid = tree.lca(x, y);
            if up {
                self.centroid ^= tree.lca(c, x) ^ tree.lca(c, y);
            }
        } else {
            self.centroid = first;
            let (mut lo, mut hi) = (1, tree.distance(c, v) + 1);
            while hi - lo > 1 {
                let mid = (lo + hi) / 2;
                let (u, ahead, ..) = cut(mid);
                if ahead > half {
                    self.centroid = u;
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
        }
        self.centroid
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        graph::Graph,
        tools::{Xorshift, testutil::for_each_tree},
    };

    #[test]
    fn incremental_centroid() {
        let mut rng = Xorshift::default();
        for_each_tree(256, |g| {
            let n = g.vertices_size();
            let root = rng.random(0..n);
            let mut center = g.rooted_tree(root).incremental_centroid();
            assert_eq!(center.centroid(), root);
            let mut weights = vec![0u64; n];
            let mut total = 0;
            for i in 0..3 * n {
                let v = rng.random(0..n);
                let w = if i < n {
                    1
                } else if i == n {
                    0
                } else if i <= n + 2 {
                    total + 1
                } else {
                    rng.random(0..=100u64)
                };
                let c = center.add(v, w);
                assert_eq!(c, center.centroid());
                total += w;
                weights[v] += w;
                for a in g.neighbors(c) {
                    let mut sum = 0;
                    let mut stack = vec![(c, a.to)];
                    while let Some((p, u)) = stack.pop() {
                        sum += weights[u];
                        for b in g.neighbors(u) {
                            if b.to != p {
                                stack.push((u, b.to));
                            }
                        }
                    }
                    assert!(sum <= total / 2);
                }
            }
        });
    }

    #[test]
    fn prefix_min_distance_sums() {
        let mut rng = Xorshift::default();
        for_each_tree(288, |g| {
            let n = g.vertices_size();
            let tree = g.rooted_tree(rng.random(0..n));
            let mut vertices: Vec<_> = (0..n).collect();
            rng.shuffle(&mut vertices);
            vertices.extend([0, 0, n - 1]);
            let weights: Vec<u64> = (1..n).map(|_| rng.random(0..=100)).collect();
            let mut sums = vec![0; n];
            let expected = vertices.iter().map(|&v| {
                let mut stack = vec![(v, n, 0)];
                while let Some((u, p, d)) = stack.pop() {
                    sums[u] += d;
                    for a in g.neighbors(u) {
                        if a.to != p {
                            stack.push((a.to, u, d + weights[a.label]));
                        }
                    }
                }
                *sums.iter().min().unwrap()
            });
            let actual = tree.prefix_min_distance_sums(|e| weights[e], vertices.iter().copied());
            assert!(actual.eq(expected));
        });
    }
}
