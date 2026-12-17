use super::{Ccwable, Complex, Float, Line, Polygon, TotalOrd, ccw::orientation};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HalfPlaneBoundary<T> {
    pub index: usize,
    pub start: Option<Complex<T>>,
    pub end: Option<Complex<T>>,
}

/// Intersects closed left half-planes in O(n log n). None means empty, an empty list the entire plane.
/// Each tight constraint contributes its feasible portion in direction order. Missing
/// endpoints are unbounded. Repeated constraints and point contacts are retained.
pub fn intersect_half_planes<T>(lines: &[Line<T>]) -> Option<Vec<HalfPlaneBoundary<T>>>
where
    T: Float + Ccwable,
{
    let Some(origin) = lines.first().map(|l| l.p1) else {
        return Some(Vec::new());
    };
    let mut scale = T::zero();
    let mut lower = Vec::new();
    let mut upper = Vec::new();
    let (mut left, mut right) = (-T::INFINITY, T::INFINITY);
    for (i, l) in lines.iter().enumerate() {
        let d = l.direction();
        let p = l.p1 - origin;
        scale = scale.max(p.re.abs());
        if d.re.approx_eq(&T::zero()) {
            if d.im > T::zero() {
                right = right.min(p.re);
            } else {
                left = left.max(p.re);
            }
        } else {
            let k = d.im / d.re;
            let b = (-k).mul_add(p.re, p.im);
            if d.re > T::zero() {
                lower.push((k, b, i));
            } else {
                upper.push((-k, -b, i));
            }
        }
    }
    let le = |a: T, b: T| a.approx_cmp_with_terms(&b, || [a, b, scale]).is_le();
    let cross_x = |i: usize, j: usize| {
        let (a, b) = (lines[i], lines[j]);
        let (u, v) = (a.direction(), b.direction());
        let t = (b.p1 - a.p1).cross_with_error_correction(v) / u.cross_with_error_correction(v);
        u.re.mul_add(t, a.p1.re - origin.re)
    };
    let mut copies = vec![Vec::new(); lines.len()];
    let mut envelope = |mut slopes: Vec<(T, T, usize)>| {
        slopes.sort_unstable_by(|a, b| {
            a.0.partial_cmp(&b.0)
                .unwrap()
                .then_with(|| b.1.total_cmp(&a.1))
        });
        let mut pieces: Vec<(T, usize)> = Vec::new();
        'next: for (_, _, i) in slopes {
            let mut start = -T::INFINITY;
            while let Some(&(x, j)) = pieces.last() {
                if lines[i].is_parallel(&lines[j]) {
                    let side = orientation(lines[j].direction(), lines[i].p1 - lines[j].p1);
                    if side.is_eq() {
                        copies[j].push(i);
                    }
                    if side.is_gt() {
                        pieces.pop();
                        continue;
                    }
                    continue 'next;
                }
                start = cross_x(i, j);
                if le(x, start) {
                    start = start.max(x);
                    break;
                }
                pieces.pop();
            }
            pieces.push((start, i));
        }
        pieces
    };
    let lower = envelope(lower);
    let upper = envelope(upper);
    let end = |pieces: &[(T, usize)], i: usize| pieces.get(i + 1).map_or(T::INFINITY, |p| p.0);
    if !lower.is_empty() && !upper.is_empty() {
        // The sum of the lower envelope and the negated upper envelope is convex.
        let (mut i, mut j) = (0, 0);
        let (mut lo, mut hi) = (T::INFINITY, -T::INFINITY);
        while i < lower.len() && j < upper.len() {
            let (x, a) = lower[i];
            let (y, d) = upper[j];
            let (u, v) = (end(&lower, i), end(&upper, j));
            let (mut l, mut r) = (x.max(y), u.min(v));
            let slope = orientation(lines[a].direction(), lines[d].direction());
            if slope.is_gt() {
                r = r.min(cross_x(a, d));
            } else if slope.is_lt() {
                l = l.max(cross_x(a, d));
            } else if orientation(lines[a].direction(), lines[d].p1 - lines[a].p1).is_lt() {
                l = T::INFINITY;
                r = -T::INFINITY;
            }
            if le(l, r) {
                lo = lo.min(l);
                hi = hi.max(r);
            }
            i += usize::from(u <= v);
            j += usize::from(v <= u);
        }
        left = left.max(lo);
        right = right.min(hi);
    }
    if !le(left, right) {
        return None;
    }
    let height = |i: usize, x: T| {
        let p = lines[i].p1 - origin;
        let d = lines[i].direction();
        (d.im / d.re).mul_add(x - p.re, p.im)
    };
    let mut out = Vec::new();
    for (pieces, sign) in [(&lower, T::one()), (&upper, -T::one())] {
        for (i, &(start, index)) in pieces.iter().enumerate() {
            let (l, r) = (start.max(left), end(pieces, i).min(right));
            if !le(l, r) {
                continue;
            }
            let point = |x: T| {
                x.is_finite()
                    .then(|| origin + Complex::new(x, height(index, x)))
            };
            let (start, end) = if sign > T::zero() {
                (point(l), point(r))
            } else {
                (point(r), point(l))
            };
            for index in std::iter::once(index).chain(copies[index].iter().copied()) {
                out.push(HalfPlaneBoundary { index, start, end });
            }
        }
    }
    let vertical = |x: T| {
        let value = |pieces: &[(T, usize)], sign: T| {
            pieces
                .iter()
                .map(|&(_, i)| height(i, x) * sign)
                .reduce(T::max)
                .map(|y| origin + Complex::new(x, y * sign))
        };
        (value(&lower, T::one()), value(&upper, -T::one()))
    };
    let l = left.is_finite().then(|| vertical(left));
    let r = right.is_finite().then(|| vertical(right));
    for (index, h) in lines.iter().enumerate() {
        if !h.direction().re.approx_eq(&T::zero()) {
            continue;
        }
        let (start, end) = if h.direction().im > T::zero() && le(h.p1.re - origin.re, right) {
            r.unwrap()
        } else if h.direction().im < T::zero() && le(left, h.p1.re - origin.re) {
            let (a, b) = l.unwrap();
            (b, a)
        } else {
            continue;
        };
        out.push(HalfPlaneBoundary { index, start, end });
    }
    out.sort_unstable_by(|a, b| {
        lines[a.index]
            .direction()
            .cmp_by_arg(lines[b.index].direction())
    });
    Some(out)
}

pub struct HalfPlanePolygon<T> {
    ps: Vec<Complex<T>>,
    area: T,
}

impl<T> HalfPlanePolygon<T>
where
    T: Float + Ccwable,
{
    pub fn from_convex_polygon(ps: Vec<Complex<T>>) -> Self {
        let area = Polygon(&ps).twice_signed_area().abs() / (T::one() + T::one());
        Self { ps, area }
    }

    pub fn as_slice(&self) -> &[Complex<T>] {
        &self.ps
    }

    pub fn area(&self) -> T {
        self.area
    }

    /// Retains the closed left side of the directed line.
    pub fn insert(&mut self, line: &Line<T>) {
        *self = Self::from_convex_polygon(Polygon(&self.ps).clip_left(line));
    }
}

impl<T> Polygon<'_, T> {
    /// Nearest-edge cells of a strictly convex counterclockwise polygon, in edge order, in O(n log n).
    pub fn nearest_edge_cells(&self) -> Vec<Vec<Complex<T>>>
    where
        T: Float + Ccwable,
    {
        let ps = self.0;
        let sides: Vec<_> = ps
            .iter()
            .zip(ps.iter().cycle().skip(1))
            .map(|(&a, &b)| (b - a).rotate90().unit())
            .collect();
        let n = ps.len();
        let mut cells: Vec<_> = (0..n).map(|i| vec![ps[i], ps[(i + 1) % n]]).collect();
        let mut left = vec![Vec::new(); n];
        let mut prev: Vec<_> = (0..n).map(|i| (i + n - 1) % n).collect();
        let mut next: Vec<_> = (0..n).map(|i| (i + 1) % n).collect();
        // Choose the longer of two equivalent bisector directions to avoid cancellation.
        let bisector = |u: Complex<T>, v: Complex<T>| {
            if u.dot(v) > T::zero() {
                u + v
            } else {
                (u - v).rotate90()
            }
        };
        // Edge b vanishes where the bisectors from its current endpoints meet.
        let center = |a: usize, b: usize, c: usize, p: Complex<T>, q: Complex<T>| {
            let u = bisector(sides[a], sides[b]);
            let v = bisector(sides[b], sides[c]);
            if orientation(u, v).is_eq() {
                return None;
            }
            let t = (q - p).cross(v) / u.cross(v);
            t.is_finite().then(|| p + u * t)
        };
        let event = |a, b: usize, c, p, q| {
            let x = center(a, b, c, p, q);
            let r = x.map_or(T::INFINITY, |x| sides[b].dot(x - ps[b]));
            (
                std::cmp::Reverse(TotalOrd(if r.is_finite() { r } else { T::INFINITY })),
                a,
                b,
                c,
            )
        };
        let mut events: std::collections::BinaryHeap<_> = (0..n)
            .map(|i| event(prev[i], i, next[i], ps[i], ps[next[i]]))
            .collect();
        for remaining in (3..=n).rev() {
            let (a, b, c) = loop {
                let (_, a, b, c) = events.pop().unwrap();
                if prev[b] == a && next[b] == c {
                    break (a, b, c);
                }
            };
            let p = *left[b].last().unwrap_or(&ps[b]);
            let x = center(a, b, c, p, *cells[b].last().unwrap()).unwrap_or(p);
            cells[a].push(x);
            cells[b].push(x);
            left[c].push(x);
            prev[b] = n;
            next[a] = c;
            prev[c] = a;
            if remaining > 3 {
                events.push(event(prev[a], a, c, *left[a].last().unwrap_or(&ps[a]), x));
                events.push(event(a, c, next[c], x, *cells[c].last().unwrap()));
            }
        }
        for (cell, l) in cells.iter_mut().zip(left) {
            cell.extend(l.into_iter().rev());
            cell.dedup();
        }
        cells
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{geometry::ConvexHull, tools::Xorshift};

    type P = Complex<f64>;

    #[test]
    fn test_boundaries() {
        use crate::tools::testutil::{for_float, integer_cases};
        for_float!(|f, value, tol, eps| {
            for n in integer_cases(1..=10000i32) {
                let s = f64::from(n) / 10.;
                let p = |x, y| Complex::new(f(x * s), f(y * s));
                let lines = [
                    Line::new(p(-1., 1.), p(1., -1.)),
                    Line::new(p(-1., 0.), p(1., 0.)),
                    Line::new(p(-3., -3.), p(2., 2.)),
                ];
                let edges = intersect_half_planes(&lines).unwrap();
                let contact = edges.iter().find(|e| e.index == 1).unwrap();
                for end in [contact.start, contact.end] {
                    assert!(value(end.unwrap().abs()) <= tol * s);
                }
            }
            for k in -16..=16 {
                let gap = f(eps * f64::from(k) / 8.);
                let vertical = |x, y| Line::new(Complex::new(x, f(0.)), Complex::new(x, f(y)));
                let lines = [vertical(gap, -1.), vertical(f(0.), 1.)];
                for pair in [lines, [lines[1], lines[0]]] {
                    let edges = intersect_half_planes(&pair);
                    assert_eq!(edges.map(|es| es.len()), (k < 8).then_some(2));
                }
            }
        });
        let p = P::new(0., 0.);
        let lines = [
            Line::new(p, P::new(1e-5, 0.)),
            Line::new(p, P::new(0., 1e-5)),
        ];
        let edges = intersect_half_planes(&lines).unwrap();
        assert_eq!(edges.len(), 2);
        assert_eq!(edges[0].end, Some(p));
        assert_eq!(edges[1].start, Some(p));
        for n in [1e7, 1e8, 1e9] {
            let lines = [
                Line::new(p, P::new(n, n + 1.)),
                Line::new(P::new(0., 1.), P::new(n - 1., n + 1.)),
            ];
            let edges = intersect_half_planes(&lines).unwrap();
            assert_eq!(edges.len(), 1);
            assert_eq!(edges[0].index, 1);
            assert!(edges[0].start.is_none() && edges[0].end.is_none());
        }
        let a = P::new(-81051863., -1e9);
        let b = P::new(-81051859., 999999994.);
        let edges = intersect_half_planes(&[Line::new(a, b), Line::new(b, a)]).unwrap();
        assert_eq!(edges.len(), 2);
        assert!(edges.iter().all(|e| e.start.is_none() && e.end.is_none()));
        let p = P::new(2e8, 1e9);
        let edges = intersect_half_planes(&[
            Line::new(P::new(0., 0.), P::new(1., 0.)),
            Line::new(p, p + P::new(1e9, 1.)),
            Line::new(p, p + P::new(1e9, -1.)),
            Line::new(p, p - P::new(1., 0.)),
        ])
        .unwrap();
        assert_eq!(edges.len(), 3);
        assert!(edges.iter().all(|e| e.start == Some(p) && e.end == Some(p)));
        let mut rng = Xorshift::default();
        for n in 0..=14 {
            for _ in 0..100 {
                let mut point = || P::new(rng.rand(9) as f64 - 4., rng.rand(9) as f64 - 4.);
                let lines: Vec<_> = (0..n)
                    .map(|_| Line::new(point(), point()))
                    .filter(|l| l.p1 != l.p2)
                    .collect();
                let out = intersect_half_planes(&lines);
                let inside = |p: P| lines.iter().all(|l| l.direction().cross(p - l.p1) >= -1e-7);
                let mut any = lines.is_empty();
                for (i, l) in lines.iter().enumerate() {
                    let mut found = false;
                    for p in lines.iter().filter_map(|h| h.intersection(l)).chain([
                        l.p1,
                        l.p1 + l.direction() * 1000.,
                        l.p1 - l.direction() * 1000.,
                    ]) {
                        if inside(p) {
                            any = true;
                            found = true;
                            let edge = out.as_ref().unwrap().iter().find(|s| s.index == i).unwrap();
                            assert!(
                                edge.start
                                    .is_none_or(|a| (p - a).dot(l.direction()) >= -1e-7)
                            );
                            assert!(edge.end.is_none_or(|b| (b - p).dot(l.direction()) >= -1e-7));
                        }
                    }
                    if let Some(edge) = out.iter().flatten().find(|s| s.index == i) {
                        assert!(found);
                        assert!(inside(edge.start.unwrap_or(l.p1 - l.direction() * 1000.)));
                        assert!(inside(edge.end.unwrap_or(l.p1 + l.direction() * 1000.)));
                    }
                }
                assert_eq!(out.is_some(), any);
            }
        }
    }

    #[test]
    fn test_clipping() {
        let square = [
            P::new(1000000.003, 700000.009),
            P::new(1600000.003, 1500000.009),
            P::new(800000.003, 2100000.009),
            P::new(200000.003, 1300000.009),
        ];
        let mut poly = HalfPlanePolygon::from_convex_polygon(square.to_vec());
        poly.insert(&Line::new(
            P::new(1180000.003, 940000.009),
            P::new(1540000.003, 1420000.009),
        ));
        assert_eq!(poly.as_slice(), square);
        let mut poly = HalfPlanePolygon::from_convex_polygon(vec![
            P::new(0., 0.),
            P::new(10., 0.),
            P::new(10., 10.),
            P::new(0., 10.),
        ]);
        for i in (-10..=240).rev() {
            let t = i as f64 / 10.;
            poly.insert(&Line::new(P::new(t, 0.), P::new(t - 1., 1.)));
            let exp = if t >= 10. {
                100. - (20. - t).max(0.).powi(2) / 2.
            } else {
                t.max(0.).powi(2) / 2.
            };
            assert!((poly.area() - exp).abs() < 1e-7);
            assert!(poly.as_slice().iter().all(|p| p.re + p.im <= t + 1e-8));
        }
    }

    #[test]
    fn test_nearest_edges() {
        let mut rng = Xorshift::default();
        let flat = [-2, -1, 0, 1, 2].map(|x| P::new(x as f64 * 5e8, (x * x) as f64));
        let hulls = (0..500).map(|_| {
            ConvexHull::from_points(
                (0..20)
                    .map(|_| P::new(rng.rand(30) as f64, rng.rand(30) as f64))
                    .collect(),
            )
            .into_vec()
        });
        for ps in std::iter::once(flat.to_vec()).chain(hulls) {
            let ps = ps.as_slice();
            let cells = Polygon(ps).nearest_edge_cells();
            let area: f64 = cells.iter().map(|c| Polygon(c).twice_signed_area()).sum();
            assert!(
                (area - Polygon(ps).twice_signed_area()).abs()
                    < 1e-9 * Polygon(ps).twice_signed_area()
            );
            for (i, cell) in cells.iter().enumerate() {
                assert!(Polygon(cell).twice_signed_area() >= 0.);
                for &p in cell {
                    let dist = |j: usize| {
                        let d = ps[(j + 1) % ps.len()] - ps[j];
                        d.cross(p - ps[j]).abs() / d.re.hypot(d.im)
                    };
                    assert!((0..ps.len()).all(|j| dist(i) <= dist(j) + 1e-7));
                }
            }
        }
    }

    #[test]
    fn repeated_constraints() {
        use crate::tools::testutil::{for_float, integer_cases};
        for_float!(|f, value, tol| {
            let mut rng = Xorshift::default();
            for n in integer_cases(1..=10000i32) {
                let s = f64::from(n) / 10.;
                let p = |x: f64, y: f64| Complex::new(f((x + 0.7) * s), f((y - 0.3) * s));
                let ps = [p(0., 0.), p(2., 0.), p(2., 2.), p(0., 2.)];
                let mut lines: Vec<_> = (0..8)
                    .map(|i| Line::new(ps[i % 4], ps[(i + 1) % 4]))
                    .collect();
                rng.shuffle(&mut lines);
                let result = intersect_half_planes(&lines).unwrap();
                assert_eq!(result.len(), lines.len());
                for e in result {
                    let l = lines[e.index];
                    assert!(value((e.start.unwrap() - l.p1).abs()) <= tol * s);
                    assert!(value((e.end.unwrap() - l.p2).abs()) <= tol * s);
                }
                let mut region = HalfPlanePolygon::from_convex_polygon(ps.to_vec());
                for i in (0..=8).rev() {
                    let x = i as f64 / 4.;
                    region.insert(&Line::new(p(x, 0.), p(x, 1.)));
                    assert!((value(region.area()) / s / s - 2. * x).abs() <= tol * 10.);
                    assert!(
                        region
                            .as_slice()
                            .iter()
                            .all(|z| value(z.re) <= (x + 0.7 + tol) * s)
                    );
                }
                let cells = Polygon(&ps).nearest_edge_cells();
                assert_eq!(cells.len(), 4);
                for cell in cells {
                    assert!(
                        (value(Polygon(&cell).twice_signed_area()) / s / s - 2.).abs() <= tol * 10.
                    );
                }
                lines.push(Line::new(p(-1., 0.), p(-1., 1.)));
                assert!(intersect_half_planes(&lines).is_none());
            }
        });
    }
}
