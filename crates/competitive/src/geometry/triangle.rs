use super::{Ccwable, Circle, Complex, Float, ccw::orientation};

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
        if orientation(u, v).is_eq() {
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
            if (two * u.dot(v)).approx_cmp(&(-u.abs() * v.abs())).is_le() {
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
            let circle = Triangle(a, b, c).circumcircle().unwrap();
            for x in [a, b, c] {
                assert!(((circle.center - x).abs() - circle.radius).abs() < 1e-10);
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
            let other = Triangle(ps[2], ps[1], ps[0]).fermat_point();
            assert!((p - other).abs() < 1e-8);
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

    #[test]
    fn decimal_triangles() {
        use crate::tools::testutil::{decimal_frames, for_float};
        for_float!(|f, value, tol| {
            for [o, u, _] in decimal_frames() {
                let p = |i: i32, j: i32| {
                    Complex::new(
                        f(f64::from(o[0] + i * u[0] - j * u[1]) / 10.),
                        f(f64::from(o[1] + i * u[1] + j * u[0]) / 10.),
                    )
                };
                let [a, b, c] = [p(0, 0), p(3, 0), p(0, 4)];
                let s = f64::from(u[0]).hypot(f64::from(u[1])) / 10.;
                assert!(Triangle(a, b, p(1, 0)).circumcircle().is_none());
                let tri = Triangle(a, b, c);
                let inc = tri.incircle();
                let circ = tri.circumcircle().unwrap();
                let e = 10. * tol * s;
                assert!(value((inc.center - p(1, 1)).abs()) <= e);
                assert!((value(inc.radius) - s).abs() <= e);
                assert!(value((circ.center - (b + c) / f(2.)).abs()) <= e);
                assert!((value(circ.radius) - 2.5 * s).abs() <= e);
                assert!(value((tri.orthocenter().unwrap() - a).abs()) <= e);
                assert!(value((tri.centroid() * f(3.) - a - b - c).abs()) <= e);
                let bisector = tri.external_bisector_direction();
                assert!(value(bisector.dot(p(1, 1) - a)).abs() <= e);
                let q = tri.fermat_point();
                let sum = (a - q).unit() + (b - q).unit() + (c - q).unit();
                assert!(value(sum.abs()) < tol * 10.);
            }
        });
    }
}
