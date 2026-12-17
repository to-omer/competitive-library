use super::{Complex, Zero};
use std::ops::{Add, Mul, Neg, Range, Sub};

/// Dynamic subset of distinct points. Indices are in increasing lexicographic order.
/// Products of three coordinate differences and their sums must fit in T.
pub struct DynamicConvexHull<T> {
    ps: Vec<Complex<T>>,
    size: usize,
    nodes: Vec<Node>,
}

#[derive(Clone, Copy)]
struct Node {
    first: usize,
    root: usize,
    bridge: [(usize, usize); 2],
}

impl<T> DynamicConvexHull<T>
where
    T: Copy + Ord + Zero + Add<Output = T> + Sub<Output = T> + Mul<Output = T> + Neg<Output = T>,
{
    pub fn from_sorted_points(ps: Vec<Complex<T>>, active: bool) -> Self {
        let size = ps.len().next_power_of_two();
        let mut hull = Self {
            size,
            ps,
            nodes: vec![
                Node {
                    first: 0,
                    root: 0,
                    bridge: [(0, 0); 2]
                };
                2 * size
            ],
        };
        if active {
            for i in 0..hull.ps.len() {
                hull.nodes[size + i] = Node {
                    first: i,
                    root: size + i,
                    bridge: [(i, i); 2],
                };
            }
            for i in (1..size).rev() {
                hull.rebuild(i);
            }
        }
        hull
    }

    pub fn set(&mut self, index: usize, active: bool) {
        let mut k = self.size + index;
        self.nodes[k] = Node {
            first: index,
            root: if active { k } else { 0 },
            bridge: [(index, index); 2],
        };
        while k > 1 {
            k /= 2;
            self.rebuild(k);
        }
    }

    /// Remove a batch of active points in increasing index order.
    pub fn remove_sorted(&mut self, indices: &[usize]) {
        self.remove(1, 0, self.size, indices);
    }

    /// Lower and upper chains from left to right, including collinear points.
    pub fn chains(&self) -> [Vec<usize>; 2] {
        std::array::from_fn(|side| {
            let mut out = Vec::new();
            self.collect(1, side, 0..self.ps.len(), &mut out);
            out
        })
    }

    pub fn min_dot_product_index(
        &self,
        range: Range<usize>,
        direction: Complex<T>,
    ) -> Option<usize> {
        let side = usize::from(direction.im < T::zero());
        let (mut l, mut r) = (range.start + self.size, range.end + self.size);
        let mut best = None;
        while l < r {
            let mut visit = |node: usize| {
                let mut k = self.nodes[node].root;
                if k == 0 {
                    return;
                }
                while k < self.size {
                    let (a, b) = self.nodes[k].bridge[side];
                    k = self.nodes
                        [2 * k + usize::from((self.ps[a] - self.ps[b]).dot(direction) > T::zero())]
                    .root;
                }
                let i = k - self.size;
                let pair = ((self.ps[i] - self.ps[range.start]).dot(direction), i);
                if best.is_none_or(|old| pair < old) {
                    best = Some(pair);
                }
            };
            if l % 2 == 1 {
                visit(l);
                l += 1;
            }
            if r % 2 == 1 {
                r -= 1;
                visit(r);
            }
            l /= 2;
            r /= 2;
        }
        best.map(|(_, i)| i)
    }

    fn remove(&mut self, k: usize, start: usize, end: usize, ids: &[usize]) {
        if ids.is_empty() {
            return;
        }
        if k >= self.size {
            self.nodes[k].root = 0;
            return;
        }
        let mid = (start + end) / 2;
        let i = ids.partition_point(|&x| x < mid);
        self.remove(2 * k, start, mid, &ids[..i]);
        self.remove(2 * k + 1, mid, end, &ids[i..]);
        let (l, r) = (self.nodes[2 * k], self.nodes[2 * k + 1]);
        if l.root == 0 || r.root == 0 {
            self.nodes[k] = if l.root == 0 { r } else { l };
            return;
        }
        // Deletions preserve any bridge whose endpoints both survive.
        self.nodes[k].first = l.first;
        for side in 0..2 {
            let (a, b) = self.nodes[k].bridge[side];
            if self.nodes[self.size + a].root == 0 || self.nodes[self.size + b].root == 0 {
                self.nodes[k].bridge[side] = self.bridge(l.root, r.root, side);
            }
        }
    }

    fn collect(&self, k: usize, side: usize, range: Range<usize>, out: &mut Vec<usize>) {
        let k = self.nodes[k].root;
        if k == 0 || range.is_empty() {
            return;
        }
        if k >= self.size {
            out.push(k - self.size);
            return;
        }
        let (a, b) = self.nodes[k].bridge[side];
        self.collect(2 * k, side, range.start..range.end.min(a + 1), out);
        self.collect(2 * k + 1, side, range.start.max(b)..range.end, out);
    }

    fn rebuild(&mut self, k: usize) {
        let (l, r) = (self.nodes[2 * k], self.nodes[2 * k + 1]);
        self.nodes[k] = if l.root == 0 {
            r
        } else if r.root == 0 {
            l
        } else {
            Node {
                first: l.first,
                root: k,
                bridge: std::array::from_fn(|side| self.bridge(l.root, r.root, side)),
            }
        };
    }

    fn bridge(&self, mut l: usize, mut r: usize, side: usize) -> (usize, usize) {
        let cross = |a: Complex<T>, b: Complex<T>, c: Complex<T>| {
            let d = (b - a).cross(c - a);
            if side == 0 { -d } else { d }
        };
        let split = self.ps[self.nodes[r].first].re;
        while l < self.size || r < self.size {
            let (i, j) = self.nodes[l].bridge[side];
            let (p, q) = self.nodes[r].bridge[side];
            let (a, b, c, d) = (self.ps[i], self.ps[j], self.ps[p], self.ps[q]);
            let u = cross(a, b, c);
            if i != j && u > T::zero() {
                l = self.nodes[l * 2].root;
            } else if p != q && cross(b, c, d) > T::zero() {
                r = self.nodes[r * 2 + 1].root;
            } else if i == j {
                r = self.nodes[r * 2].root;
            } else if p == q {
                l = self.nodes[l * 2 + 1].root;
            } else {
                // Compare the intersection of the two supporting lines with the split.
                let v = cross(b, a, d);
                if u + v == T::zero() || u * (d.re - split) + v * (c.re - split) < T::zero() {
                    l = self.nodes[l * 2 + 1].root;
                } else {
                    r = self.nodes[r * 2].root;
                }
            }
        }
        (l - self.size, r - self.size)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::Xorshift;

    #[test]
    fn test_active_chains() {
        let mut rng = Xorshift::default();
        for n in 1..=40 {
            let mut ps: Vec<_> = (0..n)
                .map(|_| Complex::new(rng.rand(12) as i64, rng.rand(12) as i64))
                .collect();
            ps.sort_unstable();
            ps.dedup();
            let n = ps.len();
            let shifted = ps.iter().map(|&p| p + Complex::new(i64::MIN, 0)).collect();
            let mut hull = DynamicConvexHull::from_sorted_points(shifted, n % 2 == 0);
            let mut on = vec![n % 2 == 0; n];
            for step in 0..3 * n {
                let i = rng.rand(n as u64) as usize;
                if step == n {
                    let remove: Vec<_> = (0..n).filter(|&j| on[j] && j % 3 != 0).collect();
                    hull.remove_sorted(&remove);
                    for j in remove {
                        on[j] = false;
                    }
                }
                on[i] = !on[i];
                if !on[i] && i.is_multiple_of(2) {
                    hull.remove_sorted(&[i]);
                } else {
                    hull.set(i, on[i]);
                }
                let ids: Vec<_> = (0..n).filter(|&i| on[i]).collect();
                for (side, chain) in hull.chains().into_iter().enumerate() {
                    let mut expected: Vec<usize> = Vec::new();
                    for &i in &ids {
                        while expected.len() >= 2 {
                            let k = expected.len();
                            let (a, b) = (ps[expected[k - 2]], ps[expected[k - 1]]);
                            let d = (b - a).cross(ps[i] - a);
                            if (side == 0 && d >= 0) || (side == 1 && d <= 0) {
                                break;
                            }
                            expected.pop();
                        }
                        expected.push(i);
                    }
                    assert_eq!(chain, expected);
                }
                for direction in [
                    Complex::new(0, 1),
                    Complex::new(1, -1),
                    Complex::new(-1, 0),
                    Complex::new(2, 3),
                ] {
                    for range in [0..n, i..n, 0..i] {
                        let expected = ids
                            .iter()
                            .filter(|i| range.contains(*i))
                            .map(|&i| ps[i].dot(direction))
                            .min();
                        assert_eq!(
                            hull.min_dot_product_index(range, direction)
                                .map(|i| ps[i].dot(direction)),
                            expected
                        );
                    }
                }
            }
        }
    }
}
