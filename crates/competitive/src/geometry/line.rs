use super::{
    Approx, Ccw, Ccwable, Complex, Float,
    ccw::{dot_sign, orientation},
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Line<T> {
    pub p1: Complex<T>,
    pub p2: Complex<T>,
}

impl<T> Line<T> {
    pub fn new(p1: Complex<T>, p2: Complex<T>) -> Self {
        Line { p1, p2 }
    }
}

impl<T> Line<T>
where
    T: Ccwable,
{
    pub fn direction(&self) -> Complex<T> {
        self.p2 - self.p1
    }

    pub fn ccw(&self, p: Complex<T>) -> Ccw {
        Ccw::new(self.p1, self.p2, p)
    }

    pub fn is_parallel(&self, other: &Self) -> bool {
        orientation(self.direction(), other.direction()).is_eq()
    }

    pub fn is_orthogonal(&self, other: &Self) -> bool {
        dot_sign(self.direction(), other.direction()).is_eq()
    }
}

impl<T> Line<T>
where
    T: Ccwable + Float,
{
    pub fn projection(&self, p: Complex<T>) -> Complex<T> {
        let e = self.direction().unit();
        self.p1 + e * (p - self.p1).dot(e)
    }

    pub fn reflection(&self, p: Complex<T>) -> Complex<T> {
        let d = self.projection(p) - p;
        p + d + d
    }

    pub fn intersection(&self, other: &Self) -> Option<Complex<T>> {
        (!self.is_parallel(other)).then(|| {
            let d = self.direction().cross(other.direction());
            self.p1 + self.direction() * ((other.p1 - self.p1).cross(other.direction()) / d)
        })
    }

    pub fn perpendicular_bisector(a: Complex<T>, b: Complex<T>) -> Self {
        let m = (a + b) / (T::one() + T::one());
        Self::new(m, m + (b - a).rotate90())
    }

    pub fn distance_to_point(&self, p: Complex<T>) -> T {
        self.direction().cross(p - self.p1).abs() / self.direction().abs()
    }

    /// Orientation-preserving similarity taking the endpoints of this line to those of target.
    pub fn transform_point_to(&self, target: &Self, p: Complex<T>) -> Complex<T> {
        target.p1 + (p - self.p1) * (target.direction() / self.direction())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LineSegment<T> {
    pub p1: Complex<T>,
    pub p2: Complex<T>,
}

impl<T> LineSegment<T> {
    pub fn new(p1: Complex<T>, p2: Complex<T>) -> Self {
        LineSegment { p1, p2 }
    }

    pub fn ordered_endpoints(&self) -> (Complex<T>, Complex<T>)
    where
        T: Copy + Ord,
    {
        if self.p1 <= self.p2 {
            (self.p1, self.p2)
        } else {
            (self.p2, self.p1)
        }
    }
}

impl<T> LineSegment<T>
where
    T: Ccwable,
{
    pub fn direction(&self) -> Complex<T> {
        self.p2 - self.p1
    }

    pub fn ccw(&self, p: Complex<T>) -> Ccw {
        Ccw::new(self.p1, self.p2, p)
    }

    pub fn is_parallel(&self, other: &Self) -> bool {
        orientation(self.direction(), other.direction()).is_eq()
    }

    pub fn is_orthogonal(&self, other: &Self) -> bool {
        dot_sign(self.direction(), other.direction()).is_eq()
    }

    pub fn intersects(&self, other: &Self) -> bool {
        self.intersection_by(other, || self.p1).is_some()
    }

    pub fn contains(&self, p: Complex<T>) -> bool {
        if self.p1.map(Approx) == self.p2.map(Approx) {
            self.p1.map(Approx) == p.map(Approx)
        } else {
            self.ccw(p) == Ccw::OnSegment
        }
    }

    #[inline(always)]
    fn intersection_by(
        &self,
        other: &Self,
        crossing: impl FnOnce() -> Complex<T>,
    ) -> Option<Complex<T>> {
        if self.p1.map(Approx) == self.p2.map(Approx) {
            return other.contains(self.p1).then_some(self.p1);
        }
        if other.p1.map(Approx) == other.p2.map(Approx) {
            return (self.ccw(other.p1) == Ccw::OnSegment).then_some(other.p1);
        }
        // A first endpoint on the segment makes the second test immaterial.
        let a = self.ccw(other.p1);
        let b = if a == Ccw::OnSegment {
            a
        } else {
            self.ccw(other.p2)
        };
        if a as i8 * b as i8 > 0 {
            return None;
        }
        let c = other.ccw(self.p1);
        let d = if c == Ccw::OnSegment {
            c
        } else {
            other.ccw(self.p2)
        };
        if c as i8 * d as i8 > 0 {
            return None;
        }
        if a == Ccw::OnSegment {
            return Some(other.p1);
        }
        if b == Ccw::OnSegment {
            return Some(other.p2);
        }
        if c == Ccw::OnSegment {
            return Some(self.p1);
        }
        if d == Ccw::OnSegment {
            return Some(self.p2);
        }
        Some(crossing())
    }
}

impl<T> LineSegment<T>
where
    T: Ccwable + Float,
{
    pub fn projection(&self, p: Complex<T>) -> Complex<T> {
        let e = self.direction().unit();
        self.p1 + e * (p - self.p1).dot(e)
    }

    pub fn reflection(&self, p: Complex<T>) -> Complex<T> {
        let d = self.projection(p) - p;
        p + d + d
    }

    pub fn intersection(&self, other: &Self) -> Option<Complex<T>> {
        self.intersection_by(other, || {
            let d = self.direction();
            let a = d.cross(other.p1 - self.p1).abs();
            let b = d.cross(other.p2 - self.p1).abs();
            other.p1 + other.direction() * (a / (a + b))
        })
    }

    pub fn distance_to_point(&self, p: Complex<T>) -> T {
        let d = self.direction();
        if dot_sign(p - self.p1, d).is_le() {
            (p - self.p1).abs()
        } else if dot_sign(p - self.p2, d).is_ge() {
            (p - self.p2).abs()
        } else {
            Line::new(self.p1, self.p2).distance_to_point(p)
        }
    }

    pub fn distance(&self, other: &Self) -> T {
        if self.intersects(other) {
            T::zero()
        } else {
            let d1 = self.distance_to_point(other.p1);
            let d2 = self.distance_to_point(other.p2);
            let d3 = other.distance_to_point(self.p1);
            let d4 = other.distance_to_point(self.p2);
            d1.min(d2).min(d3).min(d4)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_similarity_transform() {
        use crate::tools::testutil::for_float;
        for_float!(|f, value, tol| {
            let source = Line::new(Complex::new(f(1.), f(-2.)), Complex::new(f(4.), f(5.)));
            for scale in -5..=5 {
                for angle in -5..=5 {
                    let (s, c) = f64::from(angle).sin_cos();
                    let transform = |p: Complex<_>| {
                        let (x, y) = (value(p.re), value(p.im));
                        Complex::new(
                            f((c * x - s * y) * f64::from(scale) + 7.),
                            f((s * x + c * y) * f64::from(scale) + 3.),
                        )
                    };
                    let target = Line::new(transform(source.p1), transform(source.p2));
                    for p in [source.p1, source.p2, Complex::new(f(-4.), f(9.))] {
                        assert!(
                            value((source.transform_point_to(&target, p) - transform(p)).abs())
                                < tol
                        );
                    }
                }
            }
        });
    }

    #[test]
    fn test_segment_intersection() {
        use crate::tools::testutil::{decimal_frames, for_float};
        for coords in crate::tools::testutil::exhaustive_sequences(-1i8..=1, 8..=8) {
            let p = |i: usize| Complex::new(coords[i], coords[i + 1]);
            let (a, b, c, d) = (p(0), p(2), p(4), p(6));
            let s = LineSegment::new(a, b);
            let t = LineSegment::new(c, d);
            assert_eq!(s.ordered_endpoints(), (a.min(b), a.max(b)));
            let line = Line::new(a, b);
            let other = Line::new(c, d);
            let (u, v) = ((a - b).map(i128::from), (c - d).map(i128::from));
            assert_eq!(line.is_parallel(&other), u.cross(v) == 0);
            assert_eq!(line.is_orthogonal(&other), u.dot(v) == 0);
            let wide = |p: Complex<i8>, q: Complex<i8>| {
                LineSegment::new(p.map(i64::from), q.map(i64::from))
            };
            assert_eq!(
                s.intersects(&t),
                crate::tools::testutil::segments_intersect(wide(a, b), wide(c, d))
            );
        }
        for_float!(|f, value, tol, eps| {
            for [o, u, v] in decimal_frames() {
                let p = |i: i32, j: i32| {
                    Complex::new(0, 1)
                        .map(|k: usize| f(f64::from(o[k] + i * u[k] + j * v[k]) / 10.))
                };
                let (a, b, c, d) = (p(-3, 0), p(1, 0), p(-1, 0), p(3, 0));
                let x = LineSegment::new(a, b);
                let y = LineSegment::new(d, c);
                let z = LineSegment::new(p(0, -2), p(0, 2));
                assert!(x.is_parallel(&y));
                let point = LineSegment::new(c, c);
                assert_eq!(point.intersection(&x), Some(c));
                assert_eq!(x.intersection(&point), Some(c));
                for (l, r) in [(x, y), (y, x), (x, z), (z, x), (x, LineSegment::new(b, b))] {
                    assert!(l.intersects(&r));
                    let q = l.intersection(&r).unwrap();
                    let dist = |e: LineSegment<_>| value(e.distance_to_point(q));
                    let e = tol * (1. + value((a - d).abs()));
                    assert!(dist(l) <= e && dist(r) <= e);
                    if l == z || r == z {
                        assert!(value((q - p(0, 0)).abs()) <= e);
                    }
                }
                let offset = LineSegment::new(p(-3, 1), p(1, 1));
                assert!(!x.intersects(&offset));
                assert!(x.intersection(&offset).is_none());
                assert!(value(x.distance(&offset)) > 0.);
            }
            for k in 1..=128 {
                let p = |x, y| Complex::new(f(x), f(y));
                let x = LineSegment::new(p(0., 0.), p(1., 0.));
                let delta = eps * k as f64 / 10000.;
                let y = LineSegment::new(p(0.51, eps + delta), p(0.5, eps - delta));
                for q in [x.intersection(&y).unwrap(), y.intersection(&x).unwrap()] {
                    assert!((0.5..=0.510001).contains(&value(q.re)));
                    assert!(value(q.im).abs() <= eps);
                }
            }
        });
    }

    #[test]
    fn projections_and_reflections() {
        use crate::tools::testutil::{decimal_frames, for_float};
        for_float!(|f, value, tol| {
            for [o, u, _] in decimal_frames() {
                let (x, y) = (o[0], o[1]);
                let (a, b) = (u[0], u[1]);
                let p = |i: i32, j: i32| {
                    Complex::new(
                        f(f64::from(x + i * a - j * b) / 10.),
                        f(f64::from(y + i * b + j * a) / 10.),
                    )
                };
                let l = Line::new(p(-1, 0), p(1, 0));
                let m = Line::new(p(0, 1), p(0, -1));
                let s = LineSegment::new(l.p1, l.p2);
                assert!(l.is_orthogonal(&m));
                assert!(s.is_orthogonal(&LineSegment::new(m.p1, m.p2)));
                assert!(l.intersection(&Line::new(p(-1, 1), p(1, 1))).is_none());
                let r = f64::from(a).hypot(f64::from(b)) / 10.;
                let e = tol * (1. + r);
                let q = p(0, 1);
                assert_eq!(l.ccw(q), Ccw::CounterClockwise);
                for t in [
                    l.projection(q),
                    s.projection(q),
                    l.intersection(&m).unwrap(),
                    Line::perpendicular_bisector(l.p1, l.p2).p1,
                ] {
                    assert!(value((t - p(0, 0)).abs()) <= e);
                }
                for t in [l.reflection(q), s.reflection(q)] {
                    assert!(value((t - p(0, -1)).abs()) <= e);
                }
                assert!((value(l.distance_to_point(q)) - r).abs() <= e);
                assert!((value(s.distance_to_point(p(2, 0))) - r).abs() <= e);
                assert!(value((l.transform_point_to(&m, q) - p(1, 0)).abs()) <= e);
            }
        });
    }
}
