use super::{Ccwable, Complex, Float, Line};
use std::cmp::Ordering;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Circle<T> {
    pub center: Complex<T>,
    pub radius: T,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CircleRelation {
    Coincident,
    Contained,
    InternallyTangent,
    Intersecting,
    ExternallyTangent,
    Separate,
}

impl<T> Circle<T> {
    pub fn new(center: Complex<T>, radius: T) -> Self {
        Self { center, radius }
    }
}

impl<T> Circle<T>
where
    T: Ccwable,
{
    pub fn relation(&self, other: &Self) -> CircleRelation {
        use CircleRelation::*;
        let d = (other.center - self.center).norm();
        let diff = self.radius - other.radius;
        match d.approx_cmp(&(diff * diff)) {
            Ordering::Less => Contained,
            Ordering::Equal if d.approx_eq(&T::zero()) => Coincident,
            Ordering::Equal => InternallyTangent,
            Ordering::Greater => {
                let sum = self.radius + other.radius;
                match d.approx_cmp(&(sum * sum)) {
                    Ordering::Less => Intersecting,
                    Ordering::Equal => ExternallyTangent,
                    Ordering::Greater => Separate,
                }
            }
        }
    }

    pub fn contains(&self, p: Complex<T>) -> bool {
        let d = (self.center - p).norm();
        !d.approx_cmp(&(self.radius * self.radius)).is_gt()
    }

    pub fn intersects_rectangle(&self, lower: Complex<T>, upper: Complex<T>) -> bool
    where
        T: PartialOrd,
    {
        let clamp = |x, l, r| {
            if x < l {
                l
            } else if x > r {
                r
            } else {
                x
            }
        };
        self.contains(Complex::new(
            clamp(self.center.re, lower.re, upper.re),
            clamp(self.center.im, lower.im, upper.im),
        ))
    }
}

impl<T> Circle<T>
where
    T: Ccwable + Float,
{
    /// Locus of |p-a| / |p-b| = ratio for a nonnegative ratio other than one.
    pub fn apollonius(a: Complex<T>, b: Complex<T>, ratio: T) -> Self {
        let q = ratio * ratio;
        Self::new(
            (a - b * q) / (T::one() - q),
            (a - b).abs() * ratio / (T::one() - q).abs(),
        )
    }

    pub fn circle_intersections(&self, other: &Self) -> Option<(Complex<T>, Complex<T>)> {
        let delta = other.center - self.center;
        let d = delta.abs();
        match self.relation(other) {
            kind @ (CircleRelation::InternallyTangent | CircleRelation::ExternallyTangent) => {
                let x = if kind == CircleRelation::InternallyTangent && self.radius < other.radius {
                    -self.radius
                } else {
                    self.radius
                };
                let p = self.center + delta * (x / d);
                Some((p, p))
            }
            CircleRelation::Intersecting => {
                let x =
                    (d * d + (self.radius - other.radius) * (self.radius + other.radius)) / (d + d);
                let y = (self.radius * self.radius - x * x).max(T::zero()).sqrt();
                let u = delta / d;
                let p = self.center + u * x;
                let v = u.rotate90() * y;
                Some((p + v, p - v))
            }
            _ => None,
        }
    }

    pub fn line_intersections(&self, line: &Line<T>) -> Option<(Complex<T>, Complex<T>)> {
        let p = line.projection(self.center);
        let d = (p - self.center).norm();
        match d.approx_cmp(&(self.radius * self.radius)) {
            Ordering::Greater => None,
            Ordering::Equal => Some((p, p)),
            Ordering::Less => {
                let v = line.direction().unit() * (self.radius * self.radius - d).sqrt();
                Some((p - v, p + v))
            }
        }
    }

    pub fn tangent_points(&self, p: Complex<T>) -> Option<(Complex<T>, Complex<T>)> {
        let u = p - self.center;
        let d = u.norm();
        match d.approx_cmp(&(self.radius * self.radius)) {
            Ordering::Less => None,
            Ordering::Equal => Some((p, p)),
            Ordering::Greater => {
                let q = self.radius / d.sqrt();
                let a = self.center + u * (q * q);
                let b = u.rotate90() * (q * (T::one() - q * q).sqrt());
                Some((a + b, a - b))
            }
        }
    }

    /// Pairs of points of contact. Coincident circles have no isolated tangents.
    pub fn common_tangents(&self, other: &Self) -> Vec<(Complex<T>, Complex<T>)> {
        let mut points = Vec::new();
        let delta = other.center - self.center;
        let d = delta.abs();
        if delta.norm().approx_eq(&T::zero()) {
            return points;
        }
        let u = delta / d;
        for r in [other.radius, -other.radius] {
            let diff = self.radius - r;
            let side = delta.norm().approx_cmp(&(diff * diff));
            if side.is_lt() {
                continue;
            }
            let x = if side.is_eq() {
                diff.signum()
            } else {
                diff / d
            };
            let y = if side.is_eq() {
                T::zero()
            } else {
                (T::one() - x * x).sqrt()
            };
            for t in [y, -y] {
                let normal = u * x + u.rotate90() * t;
                points.push((
                    self.center + normal * self.radius,
                    other.center + normal * r,
                ));
                if side.is_eq() {
                    break;
                }
            }
        }
        points
    }

    pub fn intersection_area(&self, other: &Self) -> T {
        use CircleRelation::*;
        let (a, b) = (self.radius, other.radius);
        match self.relation(other) {
            Separate | ExternallyTangent => return T::zero(),
            Coincident | InternallyTangent | Contained => return T::PI * a.min(b).powi(2),
            Intersecting => {}
        }
        let d = (self.center - other.center).abs();
        let h = ((a + b - d) * (a + b + d) * (d + a - b) * (d - a + b)).sqrt() / (d + d);
        let cap = |r: T, s: T| {
            let x = (d * d + (r - s) * (r + s)) / (d + d);
            r * r * h.atan2(x) - x * h
        };
        cap(a, b) + cap(b, a)
    }

    pub fn intersection_area_with_polygon(&self, ps: &[Complex<T>]) -> T {
        let mut sum = T::zero();
        let r2 = self.radius * self.radius;
        for (&a, &b) in ps.iter().zip(ps.iter().cycle().skip(1)) {
            let (a, b) = (a - self.center, b - self.center);
            let d = b - a;
            if d.norm().approx_eq(&T::zero()) {
                continue;
            }
            let t = -a.dot(d) / d.norm();
            let distance = (a + d * t).norm();
            let h = if distance.approx_cmp(&r2).is_lt() {
                ((r2 - distance) / d.norm()).sqrt()
            } else {
                T::zero()
            };
            let mut p = a;
            for s in [t - h, t + h, T::one()] {
                let q = a + d * s.clamp(T::zero(), T::one());
                let cross = p.cross(q);
                sum = sum
                    + if (p + q)
                        .norm()
                        .approx_cmp(&(r2 * (T::one() + T::one()).powi(2)))
                        .is_le()
                    {
                        cross
                    } else {
                        r2 * cross.atan2(p.dot(q))
                    };
                p = q;
            }
        }
        sum.abs() / (T::one() + T::one())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_apollonius() {
        use crate::tools::testutil::for_float;
        for_float!(|f, value, tol| {
            for a in -6..=6 {
                for b in -6..=6 {
                    let p = Complex::new(f(f64::from(a) / 10.), f(-0.2));
                    let q = Complex::new(f(0.1), f(f64::from(b) / 10.));
                    if p == q {
                        continue;
                    }
                    for k in 0..=16 {
                        let ratio = f64::from(k) / 8.;
                        if k == 8 {
                            let line = Line::perpendicular_bisector(p, q);
                            for r in [line.p1, line.p2] {
                                assert!(value((r - p).abs() - (r - q).abs()).abs() < tol);
                            }
                            assert!(
                                (value(line.distance_to_point(p)) - value((p - q).abs()) / 2.)
                                    .abs()
                                    < tol
                            );
                        } else {
                            let c = Circle::apollonius(p, q, f(ratio));
                            for i in 0..16 {
                                let r = c.center + Complex::polar(c.radius, f(f64::from(i)));
                                assert!(
                                    (value((r - p).abs()) - ratio * value((r - q).abs())).abs()
                                        < tol
                                );
                            }
                        }
                    }
                }
            }
        });
    }

    #[test]
    fn test_rectangle_intersection() {
        use crate::tools::testutil::for_float;
        for x in -5i16..=5 {
            for y in -5..=5 {
                for r in 0..=5 {
                    let expected = (-2..=3)
                        .any(|i| (-3..=1).any(|j| (x - i) * (x - i) + (y - j) * (y - j) <= r * r));
                    let integer = Circle::new(Complex::new(x, y), r);
                    assert_eq!(
                        integer.intersects_rectangle(Complex::new(-2, -3), Complex::new(3, 1)),
                        expected
                    );
                    for_float!(|f, _value, _tol| {
                        let c = Circle::new(Complex::new(f(x as f64), f(y as f64)), f(r as f64));
                        assert_eq!(
                            c.intersects_rectangle(
                                Complex::new(f(-2.), f(-3.)),
                                Complex::new(f(3.), f(1.))
                            ),
                            expected
                        );
                    });
                }
            }
        }
    }

    #[test]
    fn test_near_coincident() {
        use crate::tools::testutil::for_float;
        for_float!(|f, value, tol, eps| {
            let c = |x, y, r| Circle::new(Complex::new(f(x), f(y)), f(r));
            let point = c(0., 0., 0.);
            for i in 0..=20 {
                let d = (eps * (i as f64 + 0.5) / 10.).sqrt();
                assert_eq!(
                    point.relation(&c(d, 0., 0.)),
                    if i < 10 {
                        CircleRelation::Coincident
                    } else {
                        CircleRelation::Separate
                    }
                );
                assert_eq!(point.contains(Complex::new(f(d), f(0.))), i < 10);
            }
            for k in [1., 10., 100., 1000., 10000.] {
                let radius = k / 10.;
                let a = c(0., 0., radius * 5.);
                for (i, kind, n) in [
                    (0, CircleRelation::Contained, 0),
                    (3, CircleRelation::InternallyTangent, 1),
                    (5, CircleRelation::Intersecting, 2),
                    (7, CircleRelation::ExternallyTangent, 3),
                    (8, CircleRelation::Separate, 4),
                ] {
                    let b = c(
                        radius * i as f64 * 0.6,
                        radius * i as f64 * 0.8,
                        radius * 2.,
                    );
                    assert_eq!(a.relation(&b), kind);
                    assert_eq!(b.relation(&a), kind);
                    let points = a.circle_intersections(&b);
                    assert_eq!(points.is_some(), (1..=3).contains(&n));
                    if let Some((p, q)) = points {
                        for t in [p, q] {
                            assert!(
                                (value((t - a.center).abs()) - value(a.radius)).abs() < k * tol
                            );
                            assert!(
                                (value((t - b.center).abs()) - value(b.radius)).abs() < k * tol
                            );
                        }
                        assert_eq!(p == q, n != 2);
                    }
                    let ts = a.common_tangents(&b);
                    assert_eq!(ts.len(), n);
                    for (p, q) in ts {
                        assert!((value((p - a.center).abs()) - value(a.radius)).abs() < k * tol);
                        assert!((value((q - b.center).abs()) - value(b.radius)).abs() < k * tol);
                        assert!(value((p - a.center).dot(p - q)).abs() < tol * k * k);
                    }
                    let area = value(a.intersection_area(&b));
                    assert!(area.is_finite() && area >= 0.);
                    if n <= 1 {
                        assert!(
                            (area - std::f64::consts::PI * (2. * radius).powi(2)).abs()
                                < tol * k * k
                        );
                    }
                    if n >= 3 {
                        assert_eq!(area, 0.);
                    }
                }
                for i in 0..=10 {
                    let p = Complex::new(f(i as f64 * radius), f(0.));
                    let line = Line::new(p, p + Complex::new(f(0.), f(k)));
                    let points = a.line_intersections(&line);
                    assert_eq!(points.is_some(), i <= 5);
                    let tangents = a.tangent_points(p);
                    assert_eq!(tangents.is_some(), i >= 5);
                    for (x, y) in points.into_iter().chain(tangents) {
                        for t in [x, y] {
                            assert!((value(t.abs()) - radius * 5.).abs() < tol * k);
                            if i <= 5 {
                                assert!(value(t.re - p.re).abs() < tol * k);
                            } else {
                                assert!(value(t.dot(t - p)).abs() < tol * k * k);
                            }
                        }
                    }
                }
            }
        });
    }

    #[test]
    fn test_integer_relation() {
        use CircleRelation::*;
        let p = Complex::new(0i128, 0);
        for r in crate::tools::testutil::integer_cases(4i128..=1 << 60) {
            let a = Circle::new(p, r);
            assert_eq!(a.relation(&a), Coincident);
            for (x, y, expected) in [
                (r - 3, 1, Contained),
                (r - 2, 0, InternallyTangent),
                (r - 2, 1, Intersecting),
                (r + 2, 0, ExternallyTangent),
                (r + 2, 1, Separate),
            ] {
                let b = Circle::new(Complex::new(x, y), 2);
                assert_eq!(a.relation(&b), expected);
                assert_eq!(b.relation(&a), expected);
            }
        }
    }

    #[test]
    fn disk_clipping() {
        use crate::tools::testutil::{for_float, integer_cases};
        for_float!(|f, value, tol| {
            for exp in -9..=3 {
                let r = 10f64.powi(exp);
                let c = Circle::new(Complex::new(f(0.), f(0.)), f(r));
                assert!(
                    (value(c.intersection_area(&c)) / r / r - std::f64::consts::PI).abs() <= tol
                );
            }
            for n in integer_cases(1..=10000i32) {
                let r = f64::from(n) / 10.;
                let p = |x: f64, y: f64| Complex::new(f((x + 0.3) * r), f((y - 0.7) * r));
                let c = Circle::new(p(0., 0.), f(r));
                for (x, y, frac) in [(-1., -1., 1.), (0., -1., 0.5), (0., 0., 0.25), (1., 0., 0.)] {
                    let mut ps = [p(x, y), p(2., y), p(2., 2.), p(x, 2.), p(x, y)];
                    for _ in 0..2 {
                        let area = value(c.intersection_area_with_polygon(&ps));
                        assert!(
                            (area / r / r - frac * std::f64::consts::PI).abs() <= tol * 8.,
                            "{ps:?} {area}"
                        );
                        ps.reverse();
                    }
                }
            }
        });
    }
}
