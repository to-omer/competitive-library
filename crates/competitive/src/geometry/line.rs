use super::{Approx, Ccw, Ccwable, Complex, Float};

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
        Approx(self.direction().cross(other.direction())) == Approx(T::zero())
    }

    pub fn is_orthogonal(&self, other: &Self) -> bool {
        Approx(self.direction().dot(other.direction())) == Approx(T::zero())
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
        let d = self.direction().cross(other.direction());
        (Approx(d) != Approx(T::zero())).then(|| {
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
    T: Ccwable + PartialEq,
{
    pub fn direction(&self) -> Complex<T> {
        self.p2 - self.p1
    }

    pub fn ccw(&self, p: Complex<T>) -> Ccw {
        Ccw::new(self.p1, self.p2, p)
    }

    pub fn is_parallel(&self, other: &Self) -> bool {
        Approx(self.direction().cross(other.direction())) == Approx(T::zero())
    }

    pub fn is_orthogonal(&self, other: &Self) -> bool {
        Approx(self.direction().dot(other.direction())) == Approx(T::zero())
    }

    pub fn intersects(&self, other: &Self) -> bool {
        if self.p1 == self.p2 {
            return other.contains(self.p1);
        }
        if other.p1 == other.p2 {
            return self.contains(other.p1);
        }
        self.ccw(other.p1) as i8 * self.ccw(other.p2) as i8 <= 0
            && other.ccw(self.p1) as i8 * other.ccw(self.p2) as i8 <= 0
    }

    pub fn contains(&self, p: Complex<T>) -> bool {
        if self.p1 == self.p2 {
            self.p1 == p
        } else {
            self.ccw(p) == Ccw::OnSegment
        }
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
        if self.intersects(other) {
            let a = self.direction().cross(other.direction());
            let b = self.direction().cross(self.p2 - other.p1);
            if Approx(a.abs()) == Approx(T::zero()) && Approx(b.abs()) == Approx(T::zero()) {
                [other.p1, other.p2, self.p1]
                    .into_iter()
                    .find(|&p| self.contains(p) && other.contains(p))
            } else {
                Some(other.p1 + (other.direction() * b / a))
            }
        } else {
            None
        }
    }

    pub fn distance_to_point(&self, p: Complex<T>) -> T {
        let d = self.direction();
        if (p - self.p1).dot(d) <= T::zero() {
            (p - self.p1).abs()
        } else if (p - self.p2).dot(d) >= T::zero() {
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

    type P = Complex<f64>;

    #[test]
    fn test_similarity_transform() {
        let source = Line::new(P::new(1.0, -2.0), P::new(4.0, 5.0));
        for scale in -5..=5 {
            for angle in -5..=5 {
                let (s, c) = (angle as f64).sin_cos();
                let f = |p: P| {
                    P::new(c * p.re - s * p.im, s * p.re + c * p.im) * scale as f64
                        + P::new(7.0, 3.0)
                };
                let target = Line::new(f(source.p1), f(source.p2));
                for p in [source.p1, source.p2, P::new(-4.0, 9.0)] {
                    assert_eq!(
                        source.transform_point_to(&target, p).map(Approx),
                        f(p).map(Approx)
                    );
                }
            }
        }
    }
}
