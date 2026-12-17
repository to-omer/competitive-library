use super::{Ccwable, Circle, Complex, Float, One, Xorshift, Zero, ccw::orientation};
use std::{
    cmp::Ordering,
    ops::{Div, Neg},
};

/// For integers, products of four coordinate differences and their sums must fit in T.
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
    pub fn from_points(mut ps: Vec<Complex<T>>) -> Option<Self>
    where
        T: Div<Output = T>,
    {
        Xorshift::new().shuffle(&mut ps);
        Self::from_shuffled_points(&ps)
    }

    /// Compares distance to the center with the radius.
    pub fn compare(&self, p: Complex<T>) -> Ordering {
        let v = p - self.origin;
        (v.norm() * self.denominator).approx_cmp_with_terms(&v.dot(self.numerator), || {
            [
                v.norm() * self.denominator,
                v.re * self.numerator.re,
                v.im * self.numerator.im,
            ]
        })
    }

    fn from_shuffled_points(ps: &[Complex<T>]) -> Option<Self>
    where
        T: Div<Output = T>,
    {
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
                circle.origin = a;
                circle.numerator = u;
                circle.denominator = T::one();
                for &c in &ps[..j] {
                    if !circle.compare(c).is_gt() {
                        continue;
                    }
                    // Anchor at the endpoint closer to c to avoid subtracting nearly equal vectors.
                    let (origin, u, v) = if (c - b).norm() < (c - a).norm() {
                        (b, -u, c - b)
                    } else {
                        (a, u, c - a)
                    };
                    let det = u.cross(v);
                    if !orientation(u, v).is_eq() {
                        circle.origin = origin;
                        let n = (u * v.norm() - v * u.norm()).rotate90();
                        (circle.numerator, circle.denominator) = if det < T::zero() {
                            (-n, -det)
                        } else {
                            (n, det)
                        };
                        // A small denominator would shrink every subsequent power-of-a-point test.
                        if circle.denominator < T::one() {
                            circle.numerator /= circle.denominator;
                            circle.denominator = T::one();
                        }
                    }
                }
            }
        }
        Some(circle)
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
    use crate::{
        algorithm::SliceCombinationsExt,
        num::WithEpsilon,
        tools::testutil::{for_float, integer_cases},
    };

    #[test]
    fn diameter_and_circumcircle() {
        for_float!(|f, value, tol| {
            assert!(
                MinimumEnclosingCircle::from_points(Vec::<Complex<_>>::new())
                    .map(|c| value(c.circle().radius))
                    .is_none()
            );
            for n in integer_cases(1..=10000i32) {
                let s = f64::from(n) / 10.;
                for h in 0..=8 {
                    let ps = [(-3, 0), (3, 0), (0, h), (0, 0), (-3, 0)]
                        .map(|(x, y)| Complex::new(f(x as f64 * s), f(y as f64 * s)));
                    let y = if h <= 3 {
                        0.
                    } else {
                        (h * h - 9) as f64 / (2. * h as f64)
                    };
                    let expected = 3f64.hypot(y) * s;
                    let mec = MinimumEnclosingCircle::from_points(ps.to_vec()).unwrap();
                    let c = mec.circle();
                    assert!((value(c.radius) - expected).abs() <= tol * expected);
                    assert!(
                        value(c.center.re).abs() <= tol * expected
                            && (value(c.center.im) - s * y).abs() <= tol * expected
                    );
                    for p in ps {
                        assert!(!mec.compare(p).is_gt());
                    }
                    assert!(mec.compare(Complex::new(f(9. * s), f(0.))).is_gt());
                }
            }
        });
        for n in -8..=4 {
            let scale = 10f64.powi(n);
            let ps = [(0., 0.), (1., 0.), (0., 1.), (10., 10.)]
                .map(|(x, y)| Complex::new(WithEpsilon::<_, 0>(x * scale), WithEpsilon(y * scale)));
            let c = MinimumEnclosingCircle::from_points(ps.to_vec())
                .unwrap()
                .circle();
            assert!((c.radius.0 / scale - 50f64.sqrt()).abs() < 1e-9);
        }
    }

    #[test]
    fn nearby_points() {
        let p = Complex::<f64>::new;
        for i in 1..=96 {
            let s = i as f64 / 10.;
            let d = 3e-10;
            let o = p(0., 0.);
            for (points, expected) in [
                (
                    [
                        p(2e-10, d),
                        p(2e-10, 0.),
                        p(d, 1e-10),
                        p(-1.5, 1.5),
                        p(-2., -1.5),
                    ],
                    (4.5_f64 * 6.25 * 9.25).sqrt() / 10.5,
                ),
                (
                    [o, o, o, p(0., 0.3), p(0.9, 0.2)],
                    (0.09_f64 * 0.82 * 0.85).sqrt() / 0.54,
                ),
            ] {
                let ps = points.map(|v| v * s);
                let mut order = [0, 1, 2, 3, 4];
                loop {
                    let circle =
                        MinimumEnclosingCircle::from_shuffled_points(&order.map(|j| ps[j]))
                            .unwrap()
                            .circle();
                    assert!(
                        (circle.radius / s - expected).abs() < 1e-8,
                        "{ps:?} {order:?} {circle:?}"
                    );
                    assert!(
                        ps.iter()
                            .all(|&p| (circle.center - p).abs() <= circle.radius + s * 1e-8)
                    );
                    if !order.next_permutation() {
                        break;
                    }
                }
            }
        }
    }

    #[test]
    fn integer_boundary() {
        for x in integer_cases(i16::MIN..=i16::MAX - 6) {
            for h in 0..=6 {
                let ps = [(0, 0), (6, 0), (3, h), (3, h)].map(|(dx, y)| Complex::new(x + dx, y));
                let m = MinimumEnclosingCircle::from_points(ps.to_vec()).unwrap();
                let (den, cy) = if h <= 3 { (1, 0) } else { (2 * h, h * h - 9) };
                for i in 0..=6 {
                    for j in -1..=7 {
                        let a = i128::from((i - 3) * den);
                        let b = i128::from(j * den - cy);
                        let rr = i128::from(3 * den).pow(2) + i128::from(cy).pow(2);
                        assert_eq!(m.compare(Complex::new(x + i, j)), (a * a + b * b).cmp(&rr));
                    }
                }
            }
        }
    }

    #[test]
    fn nearly_coincident_boundary() {
        let p = Complex::<f64>::new;
        for i in 1..=12 {
            for j in 1..=12 {
                let delta = p(f64::from(i) * 1e-8, -f64::from(j) * 1e-8);
                for s in [0.25, 0.5, 1., 2., 4.] {
                    let ps = [p(0., 0.), p(s, 0.), p(s, s), delta];
                    let mut order = [0, 1, 2, 3];
                    loop {
                        let c = MinimumEnclosingCircle::from_shuffled_points(&order.map(|i| ps[i]))
                            .unwrap()
                            .circle();
                        let r = s / std::f64::consts::SQRT_2;
                        assert!((c.radius - r).abs() < 3e-7, "{ps:?} {order:?} {c:?}");
                        assert!(ps.iter().all(|&x| (x - c.center).abs() <= c.radius + 3e-7));
                        if !order.next_permutation() {
                            break;
                        }
                    }
                }
            }
        }
    }
}
