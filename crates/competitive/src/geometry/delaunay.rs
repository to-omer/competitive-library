use super::{Complex, UnionFind, Zero};
use std::ops::{Add, Mul, Sub};

/// A triangulation of the distinct points, represented by original indices.
pub struct DelaunayTriangulation {
    outer: usize,
    edges: Vec<HalfEdge>,
    duplicates: Vec<(usize, usize)>,
}

#[derive(Clone, Copy)]
struct HalfEdge {
    from: usize,
    next: usize,
    prev: usize,
}

impl DelaunayTriangulation {
    /// Products of four coordinate differences and their sums must fit in T.
    pub fn new<T>(ps: &[Complex<T>]) -> Self
    where
        T: Copy + Ord + Zero + Sub<Output = T> + Add<Output = T> + Mul<Output = T>,
    {
        let mut ids: Vec<_> = (0..ps.len()).collect();
        ids.sort_unstable_by_key(|&i| ps[i]);
        let mut duplicates = Vec::new();
        ids.dedup_by(|a, b| {
            if ps[*a] == ps[*b] {
                duplicates.push((*a, *b));
                true
            } else {
                false
            }
        });
        let mut mesh = Self {
            outer: usize::MAX,
            edges: Vec::with_capacity(6 * ids.len()),
            duplicates,
        };
        if ids.len() > 1 {
            let first = mesh.build(ps, &ids, &mut Vec::new()).0;
            let other = mesh.left_next(first ^ 1);
            mesh.outer = (first ^ 1).min(other).min(mesh.left_next(other));
        }
        mesh
    }

    pub fn edges(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        self.edges
            .as_chunks::<2>()
            .0
            .iter()
            .filter(|e| e[0].from != usize::MAX)
            .map(|e| (e[0].from, e[1].from))
    }

    /// Counterclockwise bounded faces.
    pub fn triangles(&self) -> impl Iterator<Item = [usize; 3]> + '_ {
        self.edges.iter().enumerate().filter_map(|(i, e)| {
            if e.from == usize::MAX {
                return None;
            }
            let j = self.left_next(i);
            let k = self.left_next(j);
            (i < j && i < k && self.left_next(k) == i && i != self.outer)
                .then(|| [e.from, self.edges[j].from, self.edges[k].from])
        })
    }

    fn left_next(&self, e: usize) -> usize {
        self.edges[e ^ 1].prev
    }

    fn splice(&mut self, a: usize, b: usize) {
        let (u, v) = (self.edges[a].next, self.edges[b].next);
        self.edges[a].next = v;
        self.edges[b].next = u;
        self.edges[u].prev = b;
        self.edges[v].prev = a;
    }

    fn add_edge(&mut self, a: usize, b: usize, free: &mut Vec<usize>) -> usize {
        let i = free.pop().unwrap_or_else(|| {
            let n = self.edges.len();
            self.edges.extend(
                [HalfEdge {
                    from: 0,
                    next: 0,
                    prev: 0,
                }; 2],
            );
            n
        });
        self.edges[i] = HalfEdge {
            from: a,
            next: i,
            prev: i,
        };
        self.edges[i + 1] = HalfEdge {
            from: b,
            next: i + 1,
            prev: i + 1,
        };
        i
    }

    fn connect(&mut self, a: usize, b: usize, free: &mut Vec<usize>) -> usize {
        let e = self.add_edge(self.edges[a ^ 1].from, self.edges[b].from, free);
        self.splice(e, self.left_next(a));
        self.splice(e ^ 1, b);
        e
    }

    fn remove(&mut self, e: usize, free: &mut Vec<usize>) {
        for i in [e, e ^ 1] {
            let HalfEdge { next, prev, .. } = self.edges[i];
            self.edges[next].prev = prev;
            self.edges[prev].next = next;
            self.edges[i].from = usize::MAX;
        }
        free.push(e & !1);
    }

    fn build<T>(
        &mut self,
        ps: &[Complex<T>],
        ids: &[usize],
        free: &mut Vec<usize>,
    ) -> (usize, usize)
    where
        T: Copy + Ord + Zero + Sub<Output = T> + Add<Output = T> + Mul<Output = T>,
    {
        if ids.len() <= 3 {
            let a = self.add_edge(ids[0], ids[1], free);
            if ids.len() == 2 {
                return (a, a ^ 1);
            }
            let b = self.add_edge(ids[1], ids[2], free);
            self.splice(a ^ 1, b);
            let d = (ps[ids[1]] - ps[ids[0]]).cross(ps[ids[2]] - ps[ids[0]]);
            if d != T::zero() {
                let c = self.connect(b, a, free);
                if d < T::zero() {
                    return (c ^ 1, c);
                }
            }
            return (a, b ^ 1);
        }
        let (lo, hi) = ids.split_at(ids.len() / 2);
        let (mut first, mut l) = self.build(ps, lo, free);
        let (mut r, mut last) = self.build(ps, hi, free);
        let point = |mesh: &Self, e: usize| ps[mesh.edges[e].from];
        let side = |mesh: &Self, e: usize, p: usize| {
            (point(mesh, e ^ 1) - point(mesh, e)).cross(point(mesh, p) - point(mesh, e))
        };
        loop {
            if side(self, l, r) > T::zero() {
                l = self.left_next(l);
            } else if side(self, r, l) < T::zero() {
                r = self.edges[r ^ 1].next;
            } else {
                break;
            }
        }
        let mut base = self.connect(r ^ 1, l, free);
        if self.edges[l].from == self.edges[first].from {
            first = base ^ 1;
        }
        if self.edges[r].from == self.edges[last].from {
            last = base;
        }
        let inside = |mesh: &Self, a, b, c, d| {
            let q = point(mesh, d);
            let (a, b, c) = (point(mesh, a) - q, point(mesh, b) - q, point(mesh, c) - q);
            a.norm() * b.cross(c) + b.norm() * c.cross(a) + c.norm() * a.cross(b) > T::zero()
        };
        loop {
            let mut left = self.edges[base ^ 1].next;
            let mut right = self.edges[base].prev;
            if side(self, base, left ^ 1) < T::zero() {
                loop {
                    let next = self.edges[left].next;
                    if !inside(self, base ^ 1, base, left ^ 1, next ^ 1) {
                        break;
                    }
                    self.remove(left, free);
                    left = next;
                }
            }
            if side(self, base, right ^ 1) < T::zero() {
                loop {
                    let prev = self.edges[right].prev;
                    if !inside(self, base ^ 1, base, right ^ 1, prev ^ 1) {
                        break;
                    }
                    self.remove(right, free);
                    right = prev;
                }
            }
            let valid_l = side(self, base, left ^ 1) < T::zero();
            let valid_r = side(self, base, right ^ 1) < T::zero();
            if !valid_l && !valid_r {
                break;
            }
            base = if !valid_l || valid_r && inside(self, left ^ 1, left, right, right ^ 1) {
                self.connect(right, base ^ 1, free)
            } else {
                self.connect(base ^ 1, left ^ 1, free)
            };
        }
        (first, last)
    }
}

/// Products of four coordinate differences and their sums must fit in T.
pub fn euclidean_mst<T>(ps: &[Complex<T>]) -> Vec<(usize, usize)>
where
    T: Copy + Ord + Zero + Sub<Output = T> + Add<Output = T> + Mul<Output = T>,
{
    let mesh = DelaunayTriangulation::new(ps);
    let mut edges: Vec<_> = mesh
        .edges()
        .map(|(a, b)| ((ps[a] - ps[b]).norm(), a, b))
        .collect();
    edges.sort_unstable_by_key(|e| e.0);
    let mut sets = UnionFind::new(ps.len());
    let mut tree = mesh.duplicates;
    for (_, a, b) in edges {
        if sets.unite(a, b) {
            tree.push((a, b));
            if tree.len() + 1 == ps.len() {
                break;
            }
        }
    }
    tree
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::{Polygon, convex_hull_boundary};

    #[test]
    fn test_delaunay_faces() {
        let mut rng = crate::tools::Xorshift::default();
        for mut ps in crate::tools::testutil::grid_subsets() {
            rng.shuffle(&mut ps);
            let mesh = DelaunayTriangulation::new(&ps);
            let mut area = 0;
            for [i, j, k] in mesh.triangles() {
                let [a, b, c] = [ps[i], ps[j], ps[k]];
                let d = (b - a).cross(c - a);
                assert!(d > 0);
                area += d;
                let (u, v) = (b - a, c - a);
                for &p in &ps {
                    let w = p - a;
                    assert!(
                        u.norm() * v.cross(w) + v.norm() * w.cross(u) + w.norm() * u.cross(v) >= 0
                    );
                }
            }
            let boundary = convex_hull_boundary(ps.clone());
            assert_eq!(area, Polygon(&boundary).twice_signed_area());
            if area > 0 {
                assert_eq!(mesh.edges().count(), 3 * ps.len() - 3 - boundary.len());
            }
        }
    }

    #[test]
    fn euclidean_tree() {
        use crate::tools::testutil::{check_spanning_tree, point_sets};
        for ps in point_sets() {
            let ps: Vec<_> = ps.iter().map(|p| p.map(i32::from)).collect();
            let edges = euclidean_mst(&ps);
            check_spanning_tree(ps.len(), &edges, |i, j| {
                (ps[i].map(i128::from) - ps[j].map(i128::from)).norm()
            });
        }
    }
}
