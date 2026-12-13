use super::{Ccwable, Circle, Complex, Float, One, Xorshift, Zero};
use std::{cmp::Ordering, ops::Neg};

#[derive(Clone, Copy, Debug)]
pub struct MinimumEnclosingCircle<T> {
    origin: Complex<T>,
    numerator: Complex<T>,
    denominator: T,
}

impl<T> MinimumEnclosingCircle<T>
where
    T: Ccwable + PartialOrd + Neg<Output = T> + One,
{
    pub fn from_points(mut ps: Vec<Complex<T>>) -> Option<Self> {
        Xorshift::new().shuffle(&mut ps);
        let mut circle = Self {
            origin: *ps.first()?,
            numerator: Complex::zero(),
            denominator: T::one(),
        };
        for (i, &a) in ps.iter().enumerate().skip(1) {
            if !circle.compare(a).is_gt() {
                continue;
            }
            circle.origin = a;
            circle.numerator = Complex::zero();
            circle.denominator = T::one();
            for (j, &b) in ps[..i].iter().enumerate() {
                if !circle.compare(b).is_gt() {
                    continue;
                }
                let u = b - a;
                circle.numerator = u;
                circle.denominator = T::one();
                for &c in &ps[..j] {
                    if !circle.compare(c).is_gt() {
                        continue;
                    }
                    let v = c - a;
                    let det = u.cross(v);
                    if det != T::zero() {
                        let n = (u * v.norm() - v * u.norm()).rotate90();
                        (circle.numerator, circle.denominator) = if det < T::zero() {
                            (-n, -det)
                        } else {
                            (n, det)
                        };
                    }
                }
            }
        }
        Some(circle)
    }

    /// Compares distance to the center with the radius.
    pub fn compare(&self, p: Complex<T>) -> Ordering {
        let v = p - self.origin;
        (v.norm() * self.denominator)
            .partial_cmp(&v.dot(self.numerator))
            .unwrap()
    }
}

impl<T> MinimumEnclosingCircle<T>
where
    T: Float,
{
    pub fn circle(&self) -> Circle<T> {
        let offset = self.numerator / (self.denominator + self.denominator);
        Circle::new(self.origin + offset, offset.abs())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Approx;

    type P = Complex<f64>;

    #[test]
    fn test_enclosing_circle_scale() {
        for scale in [1., 0.001, 1e-6] {
            let ps = [(0., 0.), (1., 0.), (0., 1.), (10., 10.)]
                .map(|(x, y)| P::new(x * scale, y * scale));
            let c = MinimumEnclosingCircle::from_points(ps.to_vec())
                .unwrap()
                .circle();
            assert_eq!(Approx(c.radius / scale), Approx(50f64.sqrt()));
            assert_eq!(
                Approx((c.center / scale - P::new(5., 5.)).abs()),
                Approx(0.)
            );
        }
    }
}
