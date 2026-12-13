use super::{Approx, ApproxOrd, Ccwable, Complex, Float, Line, LineSegment, Zero};
use std::ops::{Add, Mul, Sub};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Polygon<'a, T>(pub &'a [Complex<T>]);

impl<T> Polygon<'_, T> {
    /// Signed area times two; positive for counterclockwise input.
    pub fn twice_signed_area(&self) -> T
    where
        T: Copy + Zero + Add<Output = T> + Sub<Output = T> + Mul<Output = T>,
    {
        let ps = self.0;
        ps.iter()
            .zip(ps.iter().cycle().skip(1))
            .fold(T::zero(), |sum, (&a, &b)| sum + a.cross(b))
    }

    /// `None` if the signed area is approximately zero.
    pub fn centroid(&self) -> Option<Complex<T>>
    where
        T: Float + ApproxOrd,
    {
        let (area, moment) = self.moments();
        if Approx(area) == Approx(T::zero()) {
            None
        } else {
            Some(moment / (area + area + area))
        }
    }

    /// Signed `(twice_area, six_times_moment)`; centroid is `six_times_moment / (3 * twice_area)`.
    pub fn moments(&self) -> (T, Complex<T>)
    where
        T: Copy + Zero + Add<Output = T> + Sub<Output = T> + Mul<Output = T>,
    {
        let ps = self.0;
        ps.iter().zip(ps.iter().cycle().skip(1)).fold(
            (T::zero(), Complex::zero()),
            |(area, moment), (&a, &b)| {
                let (cross, contribution) = LineSegment::new(a, b).edge_moments();
                (area + cross, moment + contribution)
            },
        )
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Containment {
    Outside,
    Boundary,
    Inside,
}

impl<T> Polygon<'_, T> {
    /// The polygon must be simple. Collinear consecutive edges are allowed.
    pub fn is_convex(&self) -> bool
    where
        T: Ccwable,
    {
        let ps = self.0;
        let mut sign = std::cmp::Ordering::Equal;
        for i in 0..ps.len() {
            let a = ps[i];
            let b = ps[(i + 1) % ps.len()];
            let c = ps[(i + 2) % ps.len()];
            let turn = (b - a).cross(c - b).approx_cmp(&T::zero());
            if !turn.is_eq() {
                if !sign.is_eq() && sign != turn {
                    return false;
                }
                sign = turn;
            }
        }
        true
    }

    pub fn locate(&self, p: Complex<T>) -> Containment
    where
        T: Ccwable + PartialOrd,
    {
        let ps = self.0;
        let mut inside = false;
        for (&a, &b) in ps.iter().zip(ps.iter().cycle().skip(1)) {
            let (a, b) = if a.im <= b.im { (a, b) } else { (b, a) };
            let side = (b - a).cross(p - a).approx_cmp(&T::zero());
            if side.is_eq() && Approx((p - a).dot(p - b)) <= Approx(T::zero()) {
                return Containment::Boundary;
            }
            if a.im <= p.im && p.im < b.im && side.is_gt() {
                inside = !inside;
            }
        }
        if inside {
            Containment::Inside
        } else {
            Containment::Outside
        }
    }

    /// Clips a convex polygon to the closed left half-plane.
    pub fn clip_left(&self, line: &Line<T>) -> Vec<Complex<T>>
    where
        T: Ccwable + Float,
    {
        let ps = self.0;
        let mut out = Vec::new();
        let d = line.direction();
        let side = |p: Complex<T>| {
            let v = p - line.p1;
            let s = d.cross(v);
            let error = d.re.abs() * (p.im.abs() + line.p1.im.abs())
                + d.im.abs() * (p.re.abs() + line.p1.re.abs())
                + v.re.abs() * (line.p1.im.abs() + line.p2.im.abs())
                + v.im.abs() * (line.p1.re.abs() + line.p2.re.abs());
            if s.abs().approx_cmp(&(error * T::EPSILON)).is_gt() {
                s
            } else {
                T::zero()
            }
        };
        for (&a, &b) in ps.iter().zip(ps.iter().cycle().skip(1)) {
            let (x, y) = (side(a), side(b));
            if x >= T::zero() {
                out.push(a);
            }
            if x.min(y) < T::zero() && x.max(y) > T::zero() {
                out.push(a + (b - a) * (x / (x - y)));
            }
        }
        out
    }

    pub fn intersection_area(&self, b: &[Complex<T>]) -> T
    where
        T: Float,
    {
        let a = self.0;
        polygon_coverage_area(&[a, b], 1).max(T::zero())
    }
}

impl<T> LineSegment<T> {
    /// `(twice_area, six_times_moment)` contribution.
    pub fn edge_moments(&self) -> (T, Complex<T>)
    where
        T: Copy + Add<Output = T> + Sub<Output = T> + Mul<Output = T>,
    {
        let (a, b) = (self.p1, self.p2);
        let cross = a.cross(b);
        (cross, (a + b) * cross)
    }
}

/// Area of the union of simple polygons in either orientation, in O(E² log E) for E edges.
pub fn area_of_union_of_polygons<T>(polygons: &[&[Complex<T>]]) -> T
where
    T: Float,
{
    polygon_coverage_area(polygons, 0)
}

/// Splits a polygon along non-crossing diagonals given as vertex index pairs.
pub fn split_polygon_indices(n: usize, diagonals: &[(usize, usize)]) -> Vec<Vec<usize>> {
    let mut cuts: Vec<_> = diagonals
        .iter()
        .map(|&(a, b)| (a.min(b), a.max(b)))
        .collect();
    cuts.sort_unstable_by_key(|&(a, b)| b - a);
    cuts.push((0, n - 1));
    let mut next: Vec<_> = (1..=n).collect();
    cuts.into_iter()
        .map(|(a, b)| {
            let mut region = vec![a];
            let mut i = a;
            while i != b {
                i = next[i];
                region.push(i);
            }
            next[a] = b;
            region
        })
        .collect()
}

fn polygon_coverage_area<T>(polygons: &[&[Complex<T>]], depth: i32) -> T
where
    T: Float,
{
    let Some(&origin) = polygons.iter().find_map(|ps| ps.first()) else {
        return T::zero();
    };
    let extent = polygons
        .iter()
        .flat_map(|ps| ps.iter())
        .map(|&p| {
            let u = p - origin;
            u.re.abs().max(u.im.abs())
        })
        .fold(T::zero(), T::max);
    if extent == T::zero() {
        return T::zero();
    }
    let unit = extent * T::EPSILON * (T::one() + T::one());
    let grid = |p: Complex<T>| ((p - origin) / unit).map(T::round);
    let mut edges = Vec::new();
    for (id, &ps) in polygons.iter().enumerate() {
        let vertices: Vec<_> = ps.iter().copied().map(grid).collect();
        let ps = vertices.as_slice();
        let area = Polygon(ps).twice_signed_area();
        if area == T::zero() {
            continue;
        }
        for (&a, &b) in ps.iter().zip(ps.iter().cycle().skip(1)) {
            if a != b {
                edges.push(if area > T::zero() {
                    (id, a, b)
                } else {
                    (id, b, a)
                });
            }
        }
    }
    let mut sum = T::zero();
    let mut events = Vec::new();
    for &(i, a, b) in &edges {
        let u = b - a;
        events.clear();
        for &(j, c, d) in &edges {
            if i == j {
                continue;
            }
            let v = d - c;
            // On the shared grid all coordinate differences are exact.
            let x = u.cross_with_error_correction(c - a);
            let y = u.cross_with_error_correction(d - a);
            if (x < T::zero()) != (y < T::zero()) {
                let t = ((c - a).dot(u) * y - (d - a).dot(u) * x) / ((y - x) * u.norm());
                events.push((t, if x < y { -1 } else { 1 }));
            } else if i > j && x == T::zero() && y == T::zero() && u.dot(v) > T::zero() {
                // Keep one copy of a shared edge with the same interior side.
                events.push(((c - a).dot(u) / u.norm(), 1));
                events.push(((d - a).dot(u) / u.norm(), -1));
            }
        }
        events.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        let (mut last, mut covered, mut visible) = (T::zero(), 0, T::zero());
        for &(t, delta) in &events {
            let t = t.clamp(T::zero(), T::one());
            if covered == depth {
                visible = visible + (t - last);
            }
            covered += delta;
            last = t;
        }
        if covered == depth {
            visible = visible + (T::one() - last);
        }
        sum = sum + a.cross(b) * visible;
    }
    sum * unit * unit / (T::one() + T::one())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{num::WithEpsilon, tools::testutil::exhaustive_sequences};

    type P = Complex<i128>;

    #[test]
    fn test_polygon_moments() {
        let points: Vec<_> = (-1..=1)
            .flat_map(|x| (-1..=1).map(move |y| P::new(x, y)))
            .collect();
        for mut ps in exhaustive_sequences(points.iter().copied(), 0..=5) {
            let mut area = 0;
            let mut moment = P::zero();
            if let Some(&first) = ps.first() {
                for triangle in ps[1..].windows(2) {
                    let cross = (triangle[0] - first).cross(triangle[1] - first);
                    area += cross;
                    moment += (first + triangle[0] + triangle[1]) * cross;
                }
            }
            assert_eq!(Polygon(&ps).twice_signed_area(), area);
            assert_eq!(Polygon(&ps).moments(), (area, moment));
            ps.reverse();
            assert_eq!(Polygon(&ps).moments(), (-area, -moment));
            let translation = P::new(1000000000, -2000000000);
            for p in &mut ps {
                *p += translation;
            }
            assert_eq!(
                Polygon(&ps).moments(),
                (-area, -moment - translation * (3 * area))
            );
            if !ps.is_empty() {
                ps.push(ps[0]);
                ps.rotate_left(1);
                assert_eq!(
                    Polygon(&ps).moments(),
                    (-area, -moment - translation * (3 * area))
                );
            }
        }
        let triangle = [P::new(1, 0), P::new(0, 1), P::zero()];
        let scale = 1000000000000;
        let scaled = triangle.map(|p| p * scale);
        let (area, moment) = Polygon(&triangle).moments();
        assert_eq!(
            Polygon(&scaled).moments(),
            (area * scale * scale, moment * scale * scale * scale)
        );
    }

    #[test]
    fn test_polygon_centroid() {
        let points: Vec<_> = (-1..=1)
            .flat_map(|x| (-1..=1).map(move |y| P::new(x, y)))
            .collect();
        let empty: [Complex<f64>; 0] = [];
        assert_eq!(Polygon(&empty).centroid(), None);
        for &a in &points {
            for &b in &points {
                for &c in &points {
                    let mut ps = [a, b, c].map(|p| p.map(|x| x as f64));
                    if (b - a).cross(c - a) == 0 {
                        assert_eq!(Polygon(&ps).centroid(), None);
                    } else {
                        let expected = (ps[0] + ps[1] + ps[2]) / 3.0;
                        let got = Polygon(&ps).centroid().unwrap();
                        assert_eq!(got.map(Approx), expected.map(Approx));
                        ps.reverse();
                        assert_eq!(
                            Polygon(&ps).centroid().unwrap().map(Approx),
                            expected.map(Approx)
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn test_polygon_areas() {
        let a = [(0.1 + 0.2, 0.4), (0.4, 0.2), (0.1, 0.2)].map(|(x, y)| Complex::new(x, y));
        let b = [(0., 0.1), (0.3, 0.4), (0.1, 0.3)].map(|(x, y)| Complex::new(x, y));
        assert!((area_of_union_of_polygons(&[&a, &b]) - 0.045f64).abs() < 1e-14);
        assert!(Polygon(&a).intersection_area(&b) < 1e-14);
        use crate::tools::Xorshift;
        let mut rng = Xorshift::default();
        for n in 0..=8 {
            for _ in 0..60 {
                let mut polygons = Vec::new();
                for i in 0..n {
                    let (x, y) = (rng.rand(5) as f64, rng.rand(5) as f64);
                    let mut poly: Vec<_> = [(0, 0), (3, 0), (3, 1), (1, 1), (1, 3), (0, 3)]
                        .iter()
                        .map(|&(a, b)| Complex::new(x + a as f64, y + b as f64))
                        .collect();
                    if i % 3 == 0 {
                        poly.remove(3);
                        poly.remove(2);
                        poly.insert(2, Complex::new(x + 3.0, y + 3.0));
                    }
                    if i % 2 == 0 {
                        poly.reverse();
                    }
                    polygons.push(poly);
                }
                let slices: Vec<_> = polygons.iter().map(Vec::as_slice).collect();
                let mut union = 0.0;
                let mut intersection = 0.0;
                for x in 0..7 {
                    for y in 0..7 {
                        let p = Complex::new(x as f64 + 0.5, y as f64 + 0.5);
                        let count = slices
                            .iter()
                            .filter(|poly| Polygon(poly).locate(p) == Containment::Inside)
                            .count();
                        if count > 0 {
                            union += 1.0;
                        }
                        if count == 2 {
                            intersection += 1.0;
                        }
                    }
                }
                assert_eq!(Approx(area_of_union_of_polygons(&slices)), Approx(union));
                if n == 2 {
                    assert_eq!(
                        Approx(Polygon(slices[0]).intersection_area(slices[1])),
                        Approx(intersection)
                    );
                }
            }
        }
        let square = [
            Complex::new(0.0, 0.0),
            Complex::new(2.0, 0.0),
            Complex::new(2.0, 2.0),
            Complex::new(0.0, 2.0),
        ];
        let triangle = [
            Complex::new(-1.0, 0.0),
            Complex::new(2.0, 3.0),
            Complex::new(2.0, 0.0),
        ];
        for t in [Complex::zero(), Complex::new(1e9, -1e9)] {
            assert_eq!(
                Approx(Polygon(&square.map(|p| p + t)).intersection_area(&triangle.map(|p| p + t))),
                Approx(3.5)
            );
        }
    }

    #[test]
    fn test_regions() {
        for n in 3..=12 {
            for mask in 0..1 << (n - 3) {
                let diagonals: Vec<_> = (2..n - 1)
                    .filter(|&i| mask >> (i - 2) & 1 != 0)
                    .map(|i| (i, 0))
                    .collect();
                let regions = split_polygon_indices(n, &diagonals);
                let mut edges = Vec::new();
                for face in &regions {
                    for i in 0..face.len() {
                        edges.push((face[i], face[(i + 1) % face.len()]));
                    }
                }
                let mut expected: Vec<_> = (0..n).map(|i| (i, (i + 1) % n)).collect();
                for &(a, b) in &diagonals {
                    expected.extend([(a, b), (b, a)]);
                }
                edges.sort_unstable();
                expected.sort_unstable();
                assert_eq!(edges, expected);
                assert_eq!(regions.len(), diagonals.len() + 1);
            }
        }
    }

    #[test]
    fn test_small_polygon() {
        let unit = 1.0 / 16384.0;
        let v = [(0., 0.), (2., 0.), (1., 1.), (2., 2.), (0., 2.)]
            .map(|(x, y)| Complex::new(x * unit, y * unit));
        let p = Complex::new(unit / 2., unit);
        assert!(Polygon(&v).is_convex());
        assert_eq!(Polygon(&v).locate(p), Containment::Boundary);
        let v = v.map(|z| z.map(WithEpsilon::<_, { 1e-12_f64.to_bits() }>));
        assert!(!Polygon(&v).is_convex());
        assert_eq!(Polygon(&v).locate(p.map(WithEpsilon)), Containment::Inside);
    }
}
