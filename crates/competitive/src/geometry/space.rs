use super::{ApproxOrd, Float, Zero};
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
        T: Mul<Output = T> + Zero + ApproxOrd,
    {
        let c = (p - self.origin).cross(self.direction);
        [c.x, c.y, c.z].into_iter().all(|x| x.approx_eq(&T::zero()))
    }

    pub fn intersection(&self, other: &Self) -> Option<Point3D<T>>
    where
        T: Float + ApproxOrd,
    {
        let n = self.direction.cross(other.direction);
        let d = other.origin - self.origin;
        if n.norm() == T::zero() || !d.dot(n).approx_eq(&T::zero()) {
            return None;
        }
        Some(self.origin + self.direction * (d.cross(other.direction).dot(n) / n.norm()))
    }
}

impl<T> Plane3D<T>
where
    T: Copy + Sub<Output = T> + Add<Output = T> + Mul<Output = T>,
{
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
        self.normal.dot(p).approx_eq(&self.offset)
    }

    pub fn intersection_with_line(&self, line: &Line3D<T>) -> Option<Point3D<T>>
    where
        T: Float + ApproxOrd,
    {
        let den = self.normal.dot(line.direction);
        (!den.approx_eq(&T::zero())).then(|| {
            line.origin + line.direction * ((self.offset - self.normal.dot(line.origin)) / den)
        })
    }

    pub fn intersection_with_plane(&self, other: &Self) -> Option<Line3D<T>>
    where
        T: Float + ApproxOrd,
    {
        let direction = self.normal.cross(other.normal);
        let det = direction.norm();
        (det != T::zero()).then(|| Line3D {
            origin: (other.normal * self.offset - self.normal * other.offset).cross(direction)
                * det.recip(),
            direction,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_intersections() {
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
        for x in -6..=6 {
            for y in -6..=6 {
                for z in -6..=6 {
                    let p = Point3D::new(x as f64, y as f64, z as f64);
                    let (r, a, b) = p.spherical();
                    let q = Point3D::from_spherical(r, a, b);
                    assert!((q - p).norm() < 1e-20);
                    if r > 0.0 {
                        for v in [Point3D::new(r, 0.0, 0.0), -p, p] {
                            let expected =
                                2.0 * r * (p - v).norm().sqrt().atan2((p + v).norm().sqrt());
                            assert!((p.spherical_distance(v) - expected).abs() < 1e-8);
                        }
                    }
                }
            }
        }
    }
}
