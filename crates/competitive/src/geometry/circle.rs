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
        let d = T::length_key(other.center - self.center);
        match d.approx_cmp(&T::radius_key(self.radius - other.radius)) {
            Ordering::Less => Contained,
            Ordering::Equal if d.approx_eq(&T::zero()) => Coincident,
            Ordering::Equal => InternallyTangent,
            Ordering::Greater => match d.approx_cmp(&T::radius_key(self.radius + other.radius)) {
                Ordering::Less => Intersecting,
                Ordering::Equal => ExternallyTangent,
                Ordering::Greater => Separate,
            },
        }
    }

    pub fn contains(&self, p: Complex<T>) -> bool {
        let d = T::length_key(self.center - p);
        !d.approx_cmp(&T::radius_key(self.radius)).is_gt()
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
        let d = (p - self.center).abs();
        match d.approx_cmp(&self.radius) {
            Ordering::Greater => None,
            Ordering::Equal => Some((p, p)),
            Ordering::Less => {
                let v = line.direction().unit() * ((self.radius - d) * (self.radius + d)).sqrt();
                Some((p - v, p + v))
            }
        }
    }

    pub fn tangent_points(&self, p: Complex<T>) -> Option<(Complex<T>, Complex<T>)> {
        let u = p - self.center;
        let d = u.abs();
        match d.approx_cmp(&self.radius) {
            Ordering::Less => None,
            Ordering::Equal => Some((p, p)),
            Ordering::Greater => {
                let q = self.radius / d;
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
        if d.approx_eq(&T::zero()) {
            return points;
        }
        let u = delta / d;
        for r in [other.radius, -other.radius] {
            let diff = self.radius - r;
            let side = d.approx_cmp(&diff.abs());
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
        let d = (self.center - other.center).abs();
        let (a, b) = (self.radius, other.radius);
        if d >= a + b {
            return T::zero();
        }
        if d <= (a - b).abs() {
            return T::PI * a.min(b).powi(2);
        }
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
            if d.norm() == T::zero() {
                continue;
            }
            let t = -a.dot(d) / d.norm();
            let h2 = (r2 - (a + d * t).norm()) / d.norm();
            let h = h2.max(T::zero()).sqrt();
            let mut p = a;
            for s in [t - h, t + h, T::one()] {
                let q = a + d * s.clamp(T::zero(), T::one());
                let cross = p.cross(q);
                sum = sum
                    + if (p + q).norm() <= r2 * (T::one() + T::one()).powi(2) {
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
    use crate::{geometry::Approx, num::WithEpsilon};

    type P = Complex<f64>;

    #[test]
    fn test_apollonius() {
        for a in -3..=3 {
            for b in -3..=3 {
                let (p, q) = (P::new(a as f64, -2.0), P::new(1.0, b as f64));
                if p == q {
                    continue;
                }
                for k in 0..=8 {
                    let ratio = k as f64 / 4.0;
                    if ratio == 1.0 {
                        let line = Line::perpendicular_bisector(p, q);
                        for r in [line.p1, line.p2] {
                            assert!(((r - p).abs() - (r - q).abs()).abs() < 1e-9);
                        }
                        assert!((line.distance_to_point(p) - (p - q).abs() / 2.0).abs() < 1e-9);
                    } else {
                        let c = Circle::apollonius(p, q, ratio);
                        for i in 0..8 {
                            let r = c.center + P::polar(c.radius, i as f64);
                            assert!(((r - p).abs() - ratio * (r - q).abs()).abs() < 1e-9);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn test_rectangle_intersection() {
        for x in -5..=5 {
            for y in -5..=5 {
                for r in 0..=5 {
                    let c = Circle::new(P::new(x as f64, y as f64), r as f64);
                    let expected =
                        (-2..=3).any(|i| (-3..=1).any(|j| c.contains(P::new(i as f64, j as f64))));
                    let integer = Circle::new(Complex::new(x, y), r);
                    assert_eq!(
                        integer.intersects_rectangle(Complex::new(-2, -3), Complex::new(3, 1)),
                        expected
                    );
                    assert_eq!(
                        c.intersects_rectangle(P::new(-2.0, -3.0), P::new(3.0, 1.0)),
                        expected
                    );
                }
            }
        }
    }

    #[test]
    fn test_near_coincident() {
        let wrap = WithEpsilon::<_, { 4e-8_f64.to_bits() }>;
        let point = |x: f32| Circle::new(Complex::new(wrap(x), wrap(0.)), wrap(0.));
        assert_eq!(point(0.).relation(&point(3e-8)), CircleRelation::Coincident);
        assert_eq!(point(0.).relation(&point(4e-8)), CircleRelation::Separate);
        let p = P::new(1e9, 0.);
        let q = P::new(1e9 + 0.2, 0.);
        assert_eq!(
            Circle::new(p, 0.1).relation(&Circle::new(q, 0.1)),
            CircleRelation::Separate
        );
        let disk = |z: P| {
            Circle::new(
                z.map(WithEpsilon::<_, { 1e-6_f64.to_bits() }>),
                WithEpsilon(0.1),
            )
        };
        assert_eq!(
            disk(p).relation(&disk(q)),
            CircleRelation::ExternallyTangent
        );
        let a = Circle::new(P::new(0., 0.), 1.);
        for (x, r, n) in [(2e-8, 1.000000029, 1), (1e-9, 1.000000003, 0)] {
            let b = Circle::new(P::new(x, 0.), r);
            let ts = a.common_tangents(&b);
            assert_eq!(ts.len(), n);
            let cross = a.circle_intersections(&b);
            assert_eq!(cross.is_some(), n == 1);
            for (p, q) in ts.into_iter().chain(cross) {
                assert_eq!(Approx((p - a.center).abs()), Approx(a.radius));
                assert_eq!(Approx((q - b.center).abs()), Approx(b.radius));
            }
        }
    }

    #[test]
    fn test_integer_relation() {
        use CircleRelation::*;
        let p = Complex::new(0i128, 0);
        let r = 1i128 << 54;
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
