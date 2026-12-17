use super::{ApproxOrd, Float};
use std::ops::{Add, Mul, Neg, Sub};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Point3D<T> {
    pub x: T,
    pub y: T,
    pub z: T,
}

impl<T> Point3D<T> {
    pub fn new(x: T, y: T, z: T) -> Self {
        Self { x, y, z }
    }

    pub fn map<U>(self, mut f: impl FnMut(T) -> U) -> Point3D<U> {
        Point3D::new(f(self.x), f(self.y), f(self.z))
    }
}

impl<T> Add for Point3D<T>
where
    T: Add<Output = T>,
{
    type Output = Self;

    fn add(self, b: Self) -> Self {
        Self::new(self.x + b.x, self.y + b.y, self.z + b.z)
    }
}

impl<T> Sub for Point3D<T>
where
    T: Sub<Output = T>,
{
    type Output = Self;

    fn sub(self, b: Self) -> Self {
        Self::new(self.x - b.x, self.y - b.y, self.z - b.z)
    }
}

impl<T> Neg for Point3D<T>
where
    T: Neg<Output = T>,
{
    type Output = Self;

    fn neg(self) -> Self {
        self.map(T::neg)
    }
}

impl<T> Mul<T> for Point3D<T>
where
    T: Copy + Mul<Output = T>,
{
    type Output = Self;

    fn mul(self, b: T) -> Self {
        self.map(|a| a * b)
    }
}

impl<T> Point3D<T>
where
    T: Copy + Mul<Output = T>,
{
    pub fn dot(self, b: Self) -> T
    where
        T: Add<Output = T>,
    {
        self.x * b.x + self.y * b.y + self.z * b.z
    }

    pub fn cross(self, b: Self) -> Self
    where
        T: Sub<Output = T>,
    {
        Self::new(
            self.y * b.z - self.z * b.y,
            self.z * b.x - self.x * b.z,
            self.x * b.y - self.y * b.x,
        )
    }

    pub fn norm(self) -> T
    where
        T: Add<Output = T>,
    {
        self.dot(self)
    }

    fn dot_eq(self, p: Self, offset: T) -> bool
    where
        T: Add<Output = T> + ApproxOrd,
    {
        self.dot(p)
            .approx_cmp_with_terms(&offset, || {
                [self.x * p.x, self.y * p.y, self.z * p.z, offset]
            })
            .is_eq()
    }

    fn parallel(self, b: Self) -> bool
    where
        T: ApproxOrd,
    {
        let terms = [
            self.y * b.z,
            self.z * b.y,
            self.z * b.x,
            self.x * b.z,
            self.x * b.y,
            self.y * b.x,
        ];
        terms
            .as_chunks::<2>()
            .0
            .iter()
            .all(|[x, y]| x.approx_cmp_with_terms(y, || terms).is_eq())
    }
}

impl<T> Point3D<T>
where
    T: Float,
{
    /// Azimuth is measured from the x-axis and inclination from the z-axis.
    pub fn from_spherical(radius: T, azimuth: T, inclination: T) -> Self {
        let (s, c) = inclination.sin_cos();
        let (y, x) = azimuth.sin_cos();
        Self::new(radius * s * x, radius * s * y, radius * c)
    }

    pub fn spherical(self) -> (T, T, T) {
        let xy = self.x.hypot(self.y);
        (xy.hypot(self.z), self.y.atan2(self.x), xy.atan2(self.z))
    }

    /// Shorter arc on the sphere through both points, centered at the origin.
    pub fn spherical_distance(self, b: Self) -> T {
        self.norm().sqrt() * self.cross(b).norm().sqrt().atan2(self.dot(b))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Line3D<T> {
    pub origin: Point3D<T>,
    pub direction: Point3D<T>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plane3D<T> {
    pub normal: Point3D<T>,
    pub offset: T,
}

impl<T> Line3D<T>
where
    T: Copy + Sub<Output = T>,
{
    pub fn new(a: Point3D<T>, b: Point3D<T>) -> Self {
        Self {
            origin: a,
            direction: b - a,
        }
    }

    pub fn contains(&self, p: Point3D<T>) -> bool
    where
        T: Mul<Output = T> + ApproxOrd,
    {
        (p - self.origin).parallel(self.direction)
    }

    pub fn intersection(&self, other: &Self) -> Option<Point3D<T>>
    where
        T: Float + ApproxOrd,
    {
        let n = self.direction.cross(other.direction);
        let d = other.origin - self.origin;
        if !n.dot_eq(d, T::zero()) {
            return None;
        }
        if n == Point3D::new(T::zero(), T::zero(), T::zero())
            || self.direction.parallel(other.direction)
        {
            return None;
        }
        Some(self.origin + self.direction * (d.cross(other.direction).dot(n) / n.norm()))
    }
}

impl<T> Plane3D<T>
where
    T: Copy + Sub<Output = T> + Add<Output = T> + Mul<Output = T>,
{
    /// For integers, normal components times absolute coordinates and their sums must fit in T.
    pub fn new(a: Point3D<T>, b: Point3D<T>, c: Point3D<T>) -> Self {
        let normal = (b - a).cross(c - a);
        Self {
            normal,
            offset: normal.dot(a),
        }
    }

    pub fn contains(&self, p: Point3D<T>) -> bool
    where
        T: ApproxOrd,
    {
        self.normal.dot_eq(p, self.offset)
    }

    pub fn intersection_with_line(&self, line: &Line3D<T>) -> Option<Point3D<T>>
    where
        T: Float + ApproxOrd,
    {
        let den = self.normal.dot(line.direction);
        (!self.normal.dot_eq(line.direction, T::zero())).then(|| {
            line.origin + line.direction * ((self.offset - self.normal.dot(line.origin)) / den)
        })
    }

    pub fn intersection_with_plane(&self, other: &Self) -> Option<Line3D<T>>
    where
        T: Float + ApproxOrd,
    {
        let n = self.normal.cross(other.normal);
        let length = n.x.hypot(n.y).hypot(n.z);
        if self.normal.parallel(other.normal) {
            return None;
        }
        let direction = n * length.recip();
        Some(Line3D {
            origin: (other.normal * (self.offset / length) - self.normal * (other.offset / length))
                .cross(direction),
            direction,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_intersections() {
        use crate::tools::testutil::{decimal_frames, for_float};
        for_float!(|f, value, tol| {
            for [o, u, v] in decimal_frames() {
                let p =
                    |i: i32, j: i32, k: i32| {
                        Point3D::new(0, 1, 2).map(|a: usize| {
                            f(f64::from(
                                o[a] + i * u[a] + j * v[a] + if a == 2 { k * o[2] } else { 0 },
                            ) / 10.)
                        })
                    };
                let origin = p(0, 0, 0);
                let a = p(1, 0, 0);
                let b = p(0, 1, 0);
                let c = p(0, 0, 1);
                let plane = Plane3D::new(origin, a, b);
                let l = Line3D::new(p(-1, 0, 0), a);
                let m = Line3D::new(p(0, -1, 0), b);
                let r = tol * (1. + value(origin.norm().sqrt()));
                assert!(l.contains(p(3, 0, 0)));
                assert!(!l.contains(b));
                assert!(l.intersection(&Line3D::new(c, p(2, 0, 1))).is_none());
                assert!(l.intersection(&Line3D::new(c, p(0, 1, 1))).is_none());
                assert!(value((l.intersection(&m).unwrap() - origin).norm().sqrt()) < r);
                assert!(plane.contains(p(1, 1, 0)));
                assert!(!plane.contains(c));
                assert!(plane.intersection_with_line(&l).is_none());
                let perp = Line3D::new(c, p(0, 0, -1));
                assert!(
                    value(
                        (plane.intersection_with_line(&perp).unwrap() - origin)
                            .norm()
                            .sqrt()
                    ) < r
                );
                let parallel = Plane3D::new(c, p(1, 0, 1), p(0, 1, 1));
                assert!(
                    plane.intersection_with_plane(&parallel).is_none(),
                    "{o:?} {u:?} {v:?}"
                );
                let other = Plane3D::new(origin, a, c);
                let line = plane.intersection_with_plane(&other).unwrap();
                assert!(value((line.origin - origin).cross(line.direction).norm().sqrt()) < r);
                assert!(value((line.origin - a).cross(line.direction).norm().sqrt()) < r);
            }
        });
        let p = Point3D::<f32>::new;
        let a = p(105056., 25392., 16160.);
        let b = p(-148880., -133264., -126784.);
        let c = p(-159248., -133120., -129792.);
        assert!(Plane3D::new(a, b, c).contains(b + c - a));
        let o = p(1., 2., 3.);
        let u = p(1e5, 0., 0.);
        let v = p(0., 1e5, 0.);
        let w = p(0., 0., 1e5);
        let xy = Plane3D::new(o, o + u, o + v);
        let yz = Plane3D::new(o, o + v, o + w);
        assert!(!yz.contains(o + v * 100. + p(1., 0., 0.)));
        let line = xy.intersection_with_plane(&yz).unwrap();
        assert!(xy.contains(line.origin) && yz.contains(line.origin));
        let points: Vec<_> = (-1..=1)
            .flat_map(|x| {
                (-1..=1).flat_map(move |y| {
                    (-1..=1).map(move |z| Point3D::new(x as f64, y as f64, z as f64))
                })
            })
            .collect();
        let o = Point3D::new(3.0, 5.0, 7.0);
        for &u in &points {
            for &v in &points {
                if u.cross(v).norm() == 0.0 {
                    continue;
                }
                let plane = Plane3D::new(o, o + u, o + v);
                let l = Line3D::new(o - u, o + u);
                let m = Line3D::new(o - v, o + v);
                assert!(l.contains(o));
                assert_eq!(l.intersection(&m), Some(o));
                assert_eq!(plane.intersection_with_line(&l), None);
                for &w in &points {
                    let expected = (u.y * v.z - u.z * v.y) * w.x
                        + (v.x * u.z - v.z * u.x) * w.y
                        + (u.x * v.y - u.y * v.x) * w.z
                        == 0.0;
                    assert_eq!(plane.contains(o + w), expected);
                    if !expected {
                        let other = Plane3D::new(o, o + u, o + w);
                        let common = plane.intersection_with_plane(&other).unwrap();
                        assert!(common.contains(o) && common.contains(o + u));
                        assert_eq!(
                            plane.intersection_with_line(&Line3D::new(o + w, o - w)),
                            Some(o)
                        );
                        assert_eq!(l.intersection(&Line3D::new(o + w, o + w + v)), None);
                    }
                }
            }
        }
    }

    #[test]
    fn test_spherical() {
        use crate::tools::testutil::for_float;
        for_float!(|f, value, tol| {
            for x in -8..=8 {
                for y in -8..=8 {
                    for z in -8..=8 {
                        let p = Point3D::new(x, y, z).map(|a| f(f64::from(a) / 10.));
                        let (r, a, b) = p.spherical();
                        let q = Point3D::from_spherical(r, a, b);
                        assert!(value((q - p).norm()).sqrt() < tol);
                        if value(r) > 0. {
                            for v in [Point3D::new(r, f(0.), f(0.)), -p, p] {
                                let expected = 2.
                                    * value(r)
                                    * value((p - v).norm())
                                        .sqrt()
                                        .atan2(value((p + v).norm()).sqrt());
                                assert!((value(p.spherical_distance(v)) - expected).abs() < tol);
                            }
                        }
                    }
                }
            }
        });
    }

    #[test]
    fn integer_incidence() {
        use crate::tools::testutil::integer_cases;
        for k in integer_cases(i16::MIN / 8..=i16::MAX / 8) {
            let a = Point3D::new(k, -k, k);
            let b = a + Point3D::new(1, 2, 1);
            let c = a + Point3D::new(-1, 1, 0);
            let l = Line3D::new(a, b);
            let plane = Plane3D::new(a, b, c);
            for i in -3..=3 {
                for j in -3..=3 {
                    for z in -1..=1 {
                        let p = a + (b - a) * i + (c - a) * j + Point3D::new(0, 0, z);
                        assert_eq!(l.contains(p), j == 0 && z == 0);
                        assert_eq!(plane.contains(p), z == 0);
                    }
                }
            }
        }
    }

    #[test]
    fn incidence_tolerance() {
        use crate::tools::testutil::for_float;
        for_float!(|f, value, _tol, eps| {
            for k in [0.1, 1., 10., 100., 1000., 10000.] {
                let p = |x, y, z| Point3D::new(f(x), f(y), f(z));
                let o = p(0., 0., 0.);
                let l = Line3D::new(o, p(k, 0., 0.));
                let plane = Plane3D::new(o, p(k, 0., 0.), p(0., k, 0.));
                for i in -10i32..=10 {
                    let t = f64::from(i) * eps / 4.5;
                    let q = p(0., 0., t / k / k);
                    assert_eq!(plane.contains(q), i.abs() <= 4);
                    assert_eq!(l.contains(p(k, 0., t / k)), i.abs() <= 4);
                    let m = Line3D::new(q, p(k * 0.5, k, t / k / k));
                    assert_eq!(l.intersection(&m).is_some(), i.abs() <= 4);
                    if let Some(a) = plane.intersection_with_line(&Line3D::new(q, o)) {
                        assert!(value(a.norm()).is_finite());
                    }
                }
            }
        });
    }
}
