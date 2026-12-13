use super::{Ccwable, Circle, Complex, Float, Plane3D, Point3D};

impl<T> Circle<T>
where
    T: Float + Ccwable,
{
    /// Isolated positive-radius circles tangent to all three.
    pub fn tangent_to_three(a: Self, b: Self, c: Self) -> Vec<Self> {
        let mut out = Vec::new();
        let two = T::one() + T::one();
        let eps = T::EPSILON * two.powi(6);
        let scale = a
            .radius
            .max(b.radius)
            .max(c.radius)
            .max((b.center - a.center).abs())
            .max((c.center - a.center).abs());
        if scale == T::zero() {
            return out;
        }
        let r = a.radius / scale;
        let plane = |p: Complex<T>, radius: T| {
            let d = (p - a.center) / scale;
            let s = radius / scale;
            Plane3D {
                normal: Point3D::new(d.re, d.im, s - r),
                offset: (d.norm() + (r - s) * (r + s)) / two,
            }
        };
        for rb in [b.radius, -b.radius] {
            for rc in [c.radius, -c.radius] {
                let Some(line) = plane(b.center, rb).intersection_with_plane(&plane(c.center, rc))
                else {
                    continue;
                };
                let p = line.origin;
                let v = line.direction * line.direction.norm().sqrt().recip();
                let z = p.z + r;
                let u = v.x * v.x + v.y * v.y - v.z * v.z;
                let w = p.x * v.x + p.y * v.y - z * v.z;
                let t = p.x * p.x + p.y * p.y - z * z;
                let mut emit = |s: T| {
                    let center = a.center + Complex::new(p.x + s * v.x, p.y + s * v.y) * scale;
                    let radius = (p.z + s * v.z).abs() * scale;
                    let tol = eps * (scale + radius);
                    let same = |q: &Self| {
                        (q.center - center).abs() <= tol && (q.radius - radius).abs() <= tol
                    };
                    if radius > tol && ![a, b, c].iter().any(same) && !out.iter().any(same) {
                        out.push(Self::new(center, radius));
                    }
                };
                if u.abs() <= eps {
                    if w.abs() > eps {
                        emit(-t / (two * w));
                    }
                } else {
                    let disc = w * w - u * t;
                    let error = eps * (T::one() + p.norm() + z * z);
                    if disc > error {
                        let q = -w - disc.sqrt().copysign(w);
                        emit(q / u);
                        emit(t / q);
                    } else if disc >= -error {
                        emit(-w / u);
                    }
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type P = Complex<f64>;

    #[test]
    fn test_three_tangencies() {
        for (cs, count) in [
            ([(-2, 1, 3), (2, -2, 2), (-1, 1, 4)], 4),
            ([(-2, 0, 1), (-1, 0, 2), (-3, 1, 1)], 2),
            ([(3, -3, 2), (3, 4, 2), (2, -3, 3)], 1),
            ([(3, -1, 4), (0, 3, 1), (-4, -4, 2)], 6),
            ([(4, -3, 4), (-2, -4, 2), (0, -2, 1)], 4),
        ] {
            for k in [1., 0.001, 1000.] {
                let [a, b, c] = cs
                    .map(|(x, y, r)| Circle::new(P::new(x as f64 * k, y as f64 * k), r as f64 * k));
                let solutions = Circle::tangent_to_three(a, b, c);
                assert_eq!(solutions.len(), count, "{cs:?} {k}: {solutions:?}");
                for (i, q) in solutions.iter().enumerate() {
                    assert!(q.radius > 0.);
                    assert!(!solutions[..i].iter().chain(&[a, b, c]).any(|p| {
                        (p.center - q.center).abs() + (p.radius - q.radius).abs() < 1e-7 * k
                    }));
                    for p in [a, b, c] {
                        let d = (p.center - q.center).abs();
                        assert!(
                            (d - p.radius - q.radius)
                                .abs()
                                .min((d - (p.radius - q.radius).abs()).abs())
                                < 1e-7 * k
                        );
                    }
                }
            }
        }
        for k in 1..=8 {
            let r = k as f64;
            let a = Circle::new(P::new(0., 0.), r);
            let b = Circle::new(P::new(6. * r, 0.), r);
            let c = Circle::new(P::new(0., 8. * r), r);
            let solutions = Circle::tangent_to_three(a, b, c);
            assert_eq!(solutions.len(), 8);
            for s in &solutions {
                for t in [a, b, c] {
                    let d = (s.center - t.center).abs();
                    assert!(
                        (d - s.radius - t.radius).abs() < 1e-8
                            || (d - (s.radius - t.radius).abs()).abs() < 1e-8
                    );
                }
            }
            for radius in [4. * r, 6. * r] {
                assert!(
                    solutions
                        .iter()
                        .any(|s| (s.center - P::new(3. * r, 4. * r)).abs() < 1e-8
                            && (s.radius - radius).abs() < 1e-8)
                );
            }
        }
    }
}
