use super::{
    Ccwable, Complex, LineSegment, MaxOperation, PersistentSegmentTree,
    PersistentSegmentTreeVersion, PlanarFaces, Polygon,
};
use std::{cmp::Ordering, collections::BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlanarLocation {
    Vertex(usize),
    Edge(usize),
    Face(usize),
}

pub struct PointLocation<T> {
    vertices: Vec<(Complex<T>, usize)>,
    segments: Vec<SweepSegment<T>>,
    above: Vec<usize>,
    order: Vec<usize>,
    versions: Vec<(Complex<T>, PersistentSegmentTreeVersion)>,
    tree: PersistentSegmentTree<MaxOperation<usize>>,
}

impl<T> PointLocation<T>
where
    T: Ccwable + Ord,
{
    /// Uses the same embedding and face indices as PlanarFaces.
    pub fn new(ps: &[Complex<T>], edges: &[(usize, usize)], faces: &PlanarFaces) -> Self {
        let mut vertices: Vec<_> = ps.iter().copied().zip(0..).collect();
        vertices.sort_unstable();
        let segments: Vec<_> = edges
            .iter()
            .enumerate()
            .map(|(i, &(a, b))| SweepSegment::new(ps[a], ps[b], i))
            .collect();
        let above = edges
            .iter()
            .enumerate()
            .map(|(i, &(a, b))| faces.left[2 * i + usize::from(ps[b] < ps[a])])
            .collect();
        let n = edges.len();
        let mut next = vec![n; n + 1];
        let mut events = Vec::with_capacity(2 * n);
        sweep(&segments, |s, insert, lo, _| {
            if insert {
                // Keeping expired edges in this list extends every active order.
                let i = lo.map_or(n, |p| p.id);
                next[s.id] = next[i];
                next[i] = s.id;
            }
            events.push((s.id, insert));
            true
        });
        let order: Vec<_> = std::iter::successors(Some(next[n]), |&i| (i < n).then(|| next[i]))
            .take(n)
            .collect();
        let mut rank = vec![0; n];
        for (j, &i) in order.iter().enumerate() {
            rank[i] = j;
        }
        let mut tree = PersistentSegmentTree::new(n);
        let mut version = tree.base();
        let mut versions = Vec::with_capacity(events.len());
        for (i, insert) in events {
            let s = segments[i];
            version = tree.set(version, rank[i], if insert { rank[i] + 1 } else { 0 });
            versions.push((if insert { s.a } else { s.b }, version));
        }
        Self {
            vertices,
            segments,
            above,
            order,
            versions,
            tree,
        }
    }

    pub fn locate(&self, p: Complex<T>) -> PlanarLocation {
        if let Ok(i) = self.vertices.binary_search_by_key(&p, |x| x.0) {
            return PlanarLocation::Vertex(self.vertices[i].1);
        }
        let k = self.versions.partition_point(|x| x.0 <= p);
        if k == 0 {
            return PlanarLocation::Face(0);
        }
        let (_, rank) = self
            .tree
            .partition_point_acc(self.versions[k - 1].1, 0, |&i| {
                i == 0 || self.segments[self.order[i - 1]].side(p) >= T::zero()
            });
        if rank == 0 {
            return PlanarLocation::Face(0);
        }
        let i = self.order[rank - 1];
        if self.segments[i].side(p) == T::zero() {
            PlanarLocation::Edge(i)
        } else {
            PlanarLocation::Face(self.above[i])
        }
    }
}

impl<T> Polygon<'_, T> {
    pub fn is_simple(&self) -> bool
    where
        T: Ccwable + Ord,
    {
        let ps = self.0;
        let n = ps.len();
        if n < 3 || ps.iter().collect::<BTreeSet<_>>().len() != n {
            return false;
        }
        let seg: Vec<_> = (0..n)
            .map(|i| SweepSegment::new(ps[i], ps[(i + 1) % n], i))
            .collect();
        for i in 0..n {
            let (a, b, c) = (ps[i], ps[(i + 1) % n], ps[(i + 2) % n]);
            if (a - b).cross(c - b) == T::zero() && (a - b).dot(c - b) > T::zero() {
                return false;
            }
        }
        let valid = |a: SweepSegment<T>, b: SweepSegment<T>| {
            let d = a.id.abs_diff(b.id);
            d == 1
                || d == n - 1
                || !LineSegment::new(a.a, a.b).intersects(&LineSegment::new(b.a, b.b))
        };
        sweep(&seg, |s, insert, lo, hi| {
            if insert {
                lo.is_none_or(|a| valid(a, s)) && hi.is_none_or(|b| valid(s, b))
            } else {
                lo.zip(hi).is_none_or(|(a, b)| valid(a, b))
            }
        })
    }

    /// Triangulates a simple counterclockwise polygon into counterclockwise index triples.
    pub fn triangulate(&self) -> Vec<[usize; 3]>
    where
        T: Ccwable + Ord,
    {
        let ps = self.0;
        let n = ps.len();
        let prev = |i: usize| (i + n - 1) % n;
        let next = |i: usize| (i + 1) % n;
        let turn = |a: usize, b: usize, c: usize| (ps[b] - ps[a]).cross(ps[c] - ps[a]);
        let edge = |i: usize| SweepSegment::new(ps[i], ps[next(i)], i);
        let mut edges: Vec<_> = (0..n).map(|i| (i, next(i))).collect();
        let mut order: Vec<_> = (0..n).collect();
        order.sort_unstable_by_key(|&i| ps[i]);
        let mut upper: BTreeSet<SweepSegment<T>> = BTreeSet::new();
        let mut helper = vec![0; n];
        let mut merge = vec![false; n];
        for i in order {
            let (l, r) = (prev(i), next(i));
            let (leave, enter) = (ps[r] < ps[i], ps[l] > ps[i]);
            let reflex = turn(l, i, r) < T::zero();
            merge[i] = leave && !enter && reflex;
            let split = !leave && enter && reflex;
            let mut connect = |e: usize, force: bool| {
                let j = helper[e];
                if force || merge[j] {
                    edges.push((i, j));
                    merge[j] = false;
                }
                helper[e] = i;
            };
            if leave {
                upper.remove(&edge(i));
                connect(i, false);
            }
            if !leave && !enter || leave != enter && reflex {
                let point = SweepSegment::new(ps[i], ps[i], n);
                let e = upper.range(point..).next().unwrap().id;
                connect(e, split);
            }
            if enter {
                upper.insert(edge(l));
                helper[l] = i;
            }
        }
        let faces = PlanarFaces::new(ps, &edges);
        let mut out = Vec::with_capacity(n - 2);
        for face in faces.vertices.iter().skip(1) {
            let m = face.len();
            let mut order: Vec<_> = (0..m).collect();
            order.sort_unstable_by_key(|&i| ps[face[i]]);
            let first = order[0];
            let last = order[m - 1];
            let lower = |i: usize| (i + m - first) % m < (last + m - first) % m;
            let mut stack = vec![face[first], face[order[1]]];
            let mut side = lower(order[1]);
            for &i in &order[2..] {
                let v = face[i];
                let change = i == last || side != lower(i);
                let top = *stack.last().unwrap();
                while stack.len() >= 2 {
                    let k = stack.len();
                    let (a, b) = (stack[k - 2], stack[k - 1]);
                    let tri = if side { [a, b, v] } else { [b, a, v] };
                    if !change && turn(tri[0], tri[1], v) <= T::zero() {
                        break;
                    }
                    out.push(tri);
                    stack.pop();
                }
                if change {
                    stack[0] = top;
                    side = lower(i);
                }
                stack.push(v);
            }
        }
        out
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct SweepSegment<T> {
    a: Complex<T>,
    b: Complex<T>,
    id: usize,
}

impl<T> SweepSegment<T>
where
    T: Ccwable + Ord,
{
    fn new(a: Complex<T>, b: Complex<T>, id: usize) -> Self {
        Self {
            a: a.min(b),
            b: a.max(b),
            id,
        }
    }

    fn side(&self, p: Complex<T>) -> T {
        (self.b - self.a).cross(p - self.a)
    }
}

impl<T> PartialOrd for SweepSegment<T>
where
    T: Ccwable + Ord,
{
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl<T> Ord for SweepSegment<T>
where
    T: Ccwable + Ord,
{
    fn cmp(&self, other: &Self) -> Ordering {
        // Only simultaneously active segments are compared, at their later start.
        match self.a.cmp(&other.a) {
            Ordering::Less => T::zero().cmp(&self.side(other.a)),
            Ordering::Greater => other.side(self.a).cmp(&T::zero()),
            Ordering::Equal => T::zero().cmp(&(self.b - self.a).cross(other.b - other.a)),
        }
        .then_with(|| self.id.cmp(&other.id))
    }
}

fn sweep<T>(
    segments: &[SweepSegment<T>],
    mut visit: impl FnMut(
        SweepSegment<T>,
        bool,
        Option<SweepSegment<T>>,
        Option<SweepSegment<T>>,
    ) -> bool,
) -> bool
where
    T: Ccwable + Ord,
{
    let mut events = Vec::with_capacity(segments.len() * 2);
    for s in segments {
        events.push((s.a, true, s.id));
        events.push((s.b, false, s.id));
    }
    events.sort_unstable();
    let mut active = BTreeSet::new();
    for (_, insert, i) in events {
        let s = segments[i];
        if !insert {
            active.remove(&s);
        }
        let lo = active.range(..s).next_back().copied();
        let hi = active.range(s..).next().copied();
        if !visit(s, insert, lo, hi) {
            return false;
        }
        if insert {
            active.insert(s);
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::Xorshift;

    type P = Complex<i64>;

    #[test]
    fn test_location() {
        let mut rng = Xorshift::default();
        for r in 1..=36 {
            let o = P::new(-r * 5, r * 7);
            let ps = [(-r, -r), (r, -r), (r, r), (-r, r), (0, 0)].map(|(x, y)| o + P::new(x, y));
            let mut edges = [
                (0, 1),
                (2, 1),
                (2, 3),
                (0, 3),
                (4, 0),
                (1, 4),
                (2, 4),
                (4, 3),
            ];
            for edge in &mut edges {
                if rng.rand(2) == 0 {
                    *edge = (edge.1, edge.0);
                }
            }
            rng.shuffle(&mut edges);
            let f = PlanarFaces::new(&ps, &edges);
            let index = PointLocation::new(&ps, &edges, &f);
            for x in -r - 1..=r + 1 {
                for y in -r - 1..=r + 1 {
                    let p = o + P::new(x, y);
                    let expected = if let Some(i) = ps.iter().position(|&q| q == p) {
                        PlanarLocation::Vertex(i)
                    } else if let Some(i) = edges.iter().position(|&(a, b)| {
                        (ps[a] - p).cross(ps[b] - p) == 0 && (ps[a] - p).dot(ps[b] - p) <= 0
                    }) {
                        PlanarLocation::Edge(i)
                    } else {
                        PlanarLocation::Face(
                            f.vertices
                                .iter()
                                .position(|v| {
                                    v.len() == 3
                                        && v.iter()
                                            .zip(v.iter().cycle().skip(1))
                                            .all(|(&a, &b)| (ps[b] - ps[a]).cross(p - ps[a]) > 0)
                                })
                                .unwrap_or(0),
                        )
                    };
                    assert_eq!(index.locate(p), expected, "{p:?}");
                }
            }
        }
    }

    #[test]
    fn test_simplicity() {
        let mut rng = Xorshift::default();
        for n in 3..=20 {
            for _ in 0..1400 {
                let ps: Vec<_> = (0..n)
                    .map(|_| P::new(rng.rand(10) as i64, rng.rand(10) as i64))
                    .collect();
                let edge = |i: usize| LineSegment::new(ps[i], ps[(i + 1) % n]);
                let expected = (0..n).all(|i| {
                    let s = edge(i);
                    let t = edge((i + 1) % n);
                    s.p1 != s.p2
                        && !(s.direction().cross(t.direction()) == 0
                            && s.direction().dot(t.direction()) < 0)
                        && (i + 2..n).all(|j| {
                            (i == 0 && j == n - 1)
                                || !crate::tools::testutil::segments_intersect(s, edge(j))
                        })
                });
                assert_eq!(Polygon(&ps).is_simple(), expected, "{ps:?}");
            }
        }
    }

    #[test]
    fn test_triangulation() {
        let mut rng = Xorshift::default();
        for n in 3..=17 {
            for _ in 0..320 {
                let mut ps: Vec<_> = (0..n)
                    .map(|_| P::new(rng.rand(30) as i64, rng.rand(30) as i64))
                    .collect();
                loop {
                    let mut changed = false;
                    for i in 0..n {
                        for j in i + 2..n {
                            if i == 0 && j == n - 1 {
                                continue;
                            }
                            let u = LineSegment::new(ps[i], ps[i + 1]);
                            let v = LineSegment::new(ps[j], ps[(j + 1) % n]);
                            if crate::tools::testutil::segments_intersect(u, v)
                                && u.direction().cross(v.p1 - u.p1) != 0
                                && u.direction().cross(v.p2 - u.p1) != 0
                                && v.direction().cross(u.p1 - v.p1) != 0
                                && v.direction().cross(u.p2 - v.p1) != 0
                            {
                                ps[i + 1..=j].reverse();
                                changed = true;
                            }
                        }
                    }
                    if !changed {
                        break;
                    }
                }
                if !Polygon(&ps).is_simple() {
                    continue;
                }
                if Polygon(&ps).twice_signed_area() < 0 {
                    ps.reverse();
                }
                let triangles = Polygon(&ps).triangulate();
                assert_eq!(triangles.len(), n - 2);
                let mut sum = 0;
                for [i, j, k] in triangles {
                    let area = (ps[j] - ps[i]).cross(ps[k] - ps[i]);
                    assert!(area > 0, "{ps:?} {i} {j} {k}");
                    sum += area;
                }
                assert_eq!(sum, (0..n).map(|i| ps[i].cross(ps[(i + 1) % n])).sum());
            }
        }
    }
}
