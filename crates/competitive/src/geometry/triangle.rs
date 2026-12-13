use super::{Ccwable, Circle, Complex, Float};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Triangle<T>(pub Complex<T>, pub Complex<T>, pub Complex<T>);

impl<T> Triangle<T> {
    pub fn centroid(&self) -> Complex<T>
    where
        T: Float,
    {
        let &Self(a, b, c) = self;
        (a + b + c) / (T::one() + T::one() + T::one())
    }

    pub fn incircle(&self) -> Circle<T>
    where
        T: Ccwable + Float,
    {
        let &Self(a, b, c) = self;
        let (x, y, z) = ((b - c).abs(), (c - a).abs(), (a - b).abs());
        let perimeter = x + y + z;
        Circle::new(
            (a * x + b * y + c * z) / perimeter,
            (b - a).cross(c - a).abs() / perimeter,
        )
    }

    pub fn circumcircle(&self) -> Option<Circle<T>>
    where
        T: Ccwable + Float,
    {
        let &Self(a, b, c) = self;
        let (u, v) = (b - a, c - a);
        let d = u.cross(v);
        if d == T::zero() {
            return None;
        }
        let offset = (u * v.norm() - v * u.norm()).rotate90() / (d + d);
        Some(Circle::new(a + offset, offset.abs()))
    }

    pub fn orthocenter(&self) -> Option<Complex<T>>
    where
        T: Float + Ccwable,
    {
        let &Self(a, b, c) = self;
        let center = self.circumcircle()?.center;
        Some(a + b + c - center - center)
    }

    pub fn external_bisector_direction(&self) -> Complex<T>
    where
        T: Float,
    {
        let &Self(a, b, c) = self;
        (b - a).unit() - (c - a).unit()
    }

    pub fn fermat_point(&self) -> Complex<T>
    where
        T: Float + Ccwable,
    {
        let &Self(a, b, c) = self;
        let two = T::one() + T::one();
        for (p, q, r) in [(a, b, c), (b, c, a), (c, a, b)] {
            let (u, v) = (q - p, r - p);
            if two * u.dot(v) <= -u.abs() * v.abs() {
                return p;
            }
        }
        let sign = (b - a).cross(c - a).signum();
        let rot = Complex::polar(T::one(), -sign * T::FRAC_PI_3);
        let x = a + (b - a) * rot;
        let y = b + (c - b) * rot;
        let v = x - c;
        let u = y - a;
        c + v * ((a - c).cross(u) / v.cross(u))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{geometry::Approx, tools::testutil::exhaustive_sequences};

    type P = Complex<f64>;

    #[test]
    fn test_centers() {
        let ps: Vec<_> = (-2..=2)
            .flat_map(|x| (-2..=2).map(move |y| P::new(x as f64, y as f64)))
            .collect();
        for v in exhaustive_sequences(ps, 3..=3) {
            let (a, b, c) = (v[0], v[1], v[2]);
            if (b - a).cross(c - a) == 0.0 {
                assert!(Triangle(a, b, c).orthocenter().is_none());
                continue;
            }
            let h = Triangle(a, b, c).orthocenter().unwrap();
            let g = Triangle(a, b, c).centroid();
            for (p, q, r) in [(a, b, c), (b, c, a), (c, a, b)] {
                assert_eq!(Approx((h - p).dot(r - q)), Approx(0.0));
                assert_eq!(Approx((g - p).cross((q + r) / 2.0 - p)), Approx(0.0));
                let d = Triangle(p, q, r).external_bisector_direction();
                assert!(d.norm() > 0.0);
                assert_eq!(Approx(d.dot((q - p).unit() + (r - p).unit())), Approx(0.0));
            }
        }
    }

    #[test]
    fn test_fermat() {
        let points: Vec<_> = (-1..=1)
            .flat_map(|x| (-1..=1).map(move |y| P::new(x as f64, y as f64)))
            .collect();
        for ps in exhaustive_sequences(points, 3..=3) {
            let p = Triangle(ps[0], ps[1], ps[2]).fermat_point();
            let cost = |q: P| ps.iter().map(|&x| (q - x).abs()).sum::<f64>();
            let mut q = ps[0];
            for i in 0..45 {
                let step = 2.0f64.powi(-i);
                for _ in 0..4 {
                    for dx in -1..=1 {
                        for dy in -1..=1 {
                            let v = q + P::new(dx as f64, dy as f64) * step;
                            if cost(v) < cost(q) {
                                q = v;
                            }
                        }
                    }
                }
            }
            assert!((cost(q) - cost(p)).abs() < 1e-7);
        }
    }
}
