use super::{
    Approx, ApproxOrd, Ccwable, Complex, Float, Line, LineSegment, Zero,
    ccw::{dot_sign, orientation},
};
use std::ops::{Add, Mul, Sub};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Polygon<'a, T>(pub &'a [Complex<T>]);

impl<T> Polygon<'_, T> {
    /// Signed area times two; positive for counterclockwise input.
    pub fn twice_signed_area(&self) -> T
    where
        T: Copy + Zero + Add<Output = T> + Sub<Output = T> + Mul<Output = T>,
    {
        let Some((&o, ps)) = self.0.split_first() else {
            return T::zero();
        };
        ps.windows(2)
            .fold(T::zero(), |sum, w| sum + (w[0] - o).cross(w[1] - o))
    }

    /// `None` if the signed area is approximately zero.
    pub fn centroid(&self) -> Option<Complex<T>>
    where
        T: Float + ApproxOrd,
    {
        let (area, moment) = self.moments();
        if self.area_sign(area).is_eq() {
            None
        } else {
            Some(moment / (area + area + area))
        }
    }

    /// Signed `(twice_area, six_times_moment)`; centroid is `six_times_moment / (3 * twice_area)`.
    /// For integers, products of twice an area with a coordinate and their sums must fit in T.
    pub fn moments(&self) -> (T, Complex<T>)
    where
        T: Copy + Zero + Add<Output = T> + Sub<Output = T> + Mul<Output = T>,
    {
        let Some((&o, ps)) = self.0.split_first() else {
            return (T::zero(), Complex::zero());
        };
        let (area, moment): (_, Complex<T>) =
            ps.windows(2)
                .fold((T::zero(), Complex::zero()), |(area, moment), w| {
                    let (cross, contribution) = LineSegment::new(w[0] - o, w[1] - o).edge_moments();
                    (area + cross, moment + contribution)
                });
        (area, moment + o * (area + area + area))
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
            let turn = orientation(b - a, c - b);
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
            let side = orientation(b - a, p - a);
            if side.is_eq() && dot_sign(p - a, p - b).is_le() {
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
            if !orientation(d, v).is_eq() {
                d.cross(v)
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
        T: Float + ApproxOrd,
    {
        let a = self.0;
        polygon_coverage_area(&[a, b], 1).max(T::zero())
    }
}

impl<T> LineSegment<T> {
    /// `(twice_area, six_times_moment)` contribution.
    /// For integers, products of three absolute coordinates and their sums must fit in T.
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
    T: Float + ApproxOrd,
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

impl<T> Polygon<'_, T>
where
    T: Float + ApproxOrd,
{
    fn area_sign(&self, area: T) -> std::cmp::Ordering {
        area.approx_cmp_with_terms(&T::zero(), || {
            self.0.windows(2).skip(1).flat_map(|pair| {
                let a = pair[0] - self.0[0];
                let b = pair[1] - self.0[0];
                [a.re * b.im, a.im * b.re]
            })
        })
    }
}

fn polygon_coverage_area<T>(polygons: &[&[Complex<T>]], depth: i32) -> T
where
    T: Float + ApproxOrd,
{
    let Some(&origin) = polygons.iter().find_map(|ps| ps.first()) else {
        return T::zero();
    };
    let mut edges = Vec::new();
    for (id, &ps) in polygons.iter().enumerate() {
        let polygon = Polygon(ps);
        let sign = polygon.area_sign(polygon.twice_signed_area());
        if sign.is_eq() {
            continue;
        }
        for (&a, &b) in ps.iter().zip(ps.iter().cycle().skip(1)) {
            if a.map(Approx) != b.map(Approx) {
                let (a, b) = (a - origin, b - origin);
                edges.push(if sign.is_gt() { (id, a, b) } else { (id, b, a) });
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
            let side = |p| {
                if orientation(u, p - a).is_eq() {
                    T::zero()
                } else {
                    u.cross_with_error_correction(p - a)
                }
            };
            let (x, y) = (side(c), side(d));
            if (x < T::zero()) != (y < T::zero()) {
                let t = ((c - a).dot(u) * y - (d - a).dot(u) * x) / ((y - x) * u.norm());
                events.push((t, if x < y { -1 } else { 1 }));
            } else if i > j && x == T::zero() && y == T::zero() && dot_sign(u, v).is_gt() {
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
    sum / (T::one() + T::one())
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
            let mut edge_sum = (0, P::zero());
            for (&a, &b) in ps.iter().zip(ps.iter().cycle().skip(1)) {
                let (d, m) = LineSegment::new(a, b).edge_moments();
                edge_sum.0 += d;
                edge_sum.1 += m;
            }
            assert_eq!(edge_sum, (area, moment));
            assert_eq!(Polygon(&ps).twice_signed_area(), area);
            assert_eq!(Polygon(&ps).moments(), (area, moment));
            ps.reverse();
            assert_eq!(Polygon(&ps).moments(), (-area, -moment));
            let translation = P::new(1 << 80, -(1 << 81));
            for p in &mut ps {
                *p += translation;
            }
            assert_eq!(Polygon(&ps).twice_signed_area(), -area);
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
        use crate::tools::testutil::{decimal_frames, for_float};
        let points: Vec<_> = (-1..=1)
            .flat_map(|x| (-1..=1).map(move |y| P::new(x, y)))
            .collect();
        let empty: [Complex<f64>; 0] = [];
        assert_eq!(Polygon(&empty).centroid(), None);
        for &a in &points {
            for &b in &points {
                for &c in &points {
                    let mut ps = [a, b, c].map(|p| p.map(|x| x as f64 / 10.));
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
        for_float!(|f, _value, _tol| {
            for [o, u, _] in decimal_frames() {
                let ps = [-3, 1, 8].map(|i| {
                    Complex::new(0, 1).map(|k: usize| f(f64::from(o[k] + i * u[k]) / 10.))
                });
                assert_eq!(Polygon(&ps).centroid(), None);
            }
        });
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
                let mut cover = [[0; 7]; 7];
                for i in 0..n {
                    let (x, y) = (rng.rand(5) as f64, rng.rand(5) as f64);
                    for dx in 0..3 {
                        for dy in 0..3 {
                            if i % 3 == 0 || dx == 0 || dy == 0 {
                                cover[x as usize + dx][y as usize + dy] += 1;
                            }
                        }
                    }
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
                for count in cover.into_iter().flatten() {
                    union += f64::from(count > 0);
                    intersection += f64::from(count == 2);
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
                    .map(|i| ((i + mask) % n, mask % n))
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
        for exp in 14..=19 {
            let unit = 2f64.powi(-exp);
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

    #[test]
    fn decimal_squares() {
        use crate::tools::testutil::{for_float, integer_cases};
        for_float!(|f, value, tol| {
            for n in integer_cases(1..=10000i32) {
                let s = f64::from(n) / 10.;
                let p = |i: i32, j: i32| {
                    Complex::new(f((f64::from(i) + 0.3) * s), f((f64::from(j) - 0.7) * s))
                };
                let square = |i| [p(i, 0), p(i + 4, 0), p(i + 4, 4), p(i, 4)];
                let line = [p(-3, -6), p(2, 4), p(7, 14)];
                assert!(Polygon(&line).centroid().is_none());
                assert_eq!(value(area_of_union_of_polygons(&[&line])), 0.);
                let ps = square(0);
                let h = Polygon(&ps);
                assert!(h.is_convex());
                let c = h.centroid().unwrap();
                assert!(value((c - p(2, 2)).abs()) <= s * tol);
                let check = |area, expected| {
                    assert!((value(area) / s / s - expected as f64).abs() < tol * 100.)
                };
                check(h.twice_signed_area(), 32);
                for i in -5i32..=5 {
                    let q = square(i);
                    let overlap = 4 * (4 - i.abs()).max(0);
                    check(h.intersection_area(&q), overlap);
                    check(area_of_union_of_polygons(&[&ps, &q, &ps]), 32 - overlap);
                    assert_eq!(
                        h.locate(p(i, 1)),
                        match i {
                            0 | 4 => Containment::Boundary,
                            1..=3 => Containment::Inside,
                            _ => Containment::Outside,
                        }
                    );
                    let clip = h.clip_left(&Line::new(p(i, 0), p(i, 1)));
                    check(Polygon(&clip).twice_signed_area(), 8 * i.clamp(0, 4));
                }
            }
        });
    }
}
