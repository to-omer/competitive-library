use super::{Approx, Ccwable, Complex, Float, Signed};
use std::cmp::Ordering;

pub fn max_points_in_disk<T>(ps: &[Complex<T>], radius: T) -> usize
where
    T: Ccwable + Float,
{
    let mut best = 0;
    let mut events = Vec::new();
    for &p in ps {
        events.clear();
        let mut count = 0;
        for &q in ps {
            let v = q - p;
            if p.map(Approx) == q.map(Approx) {
                count += 1;
                continue;
            }
            let d = v.abs();
            let diameter = radius + radius;
            if v.norm().approx_cmp(&(diameter * diameter)).is_gt() || radius.approx_eq(&T::zero()) {
                continue;
            }
            let angle = (d / diameter).min(T::one()).acos();
            let l = (v.angle() - angle).rem_euclid(T::TAU);
            let r = (v.angle() + angle).rem_euclid(T::TAU);
            count += usize::from(l > r);
            events.extend([(l, false), (r, true)]);
        }
        events.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        best = best.max(count);
        let mut i = 0;
        while i < events.len() {
            let start = events[i].0;
            let mut ends = 0;
            while i < events.len() && events[i].0.approx_eq(&start) {
                if events[i].1 {
                    ends += 1;
                } else {
                    count += 1;
                }
                i += 1;
            }
            best = best.max(count);
            count -= ends;
        }
    }
    best
}

/// Products of six coordinate differences or diameters and their sums must fit in T.
pub fn max_points_in_disk_integer<T>(ps: &[Complex<T>], radius: T) -> usize
where
    T: Signed,
{
    let diameter = radius + radius;
    let d = diameter * diameter;
    let mut best = 0;
    let mut events = Vec::new();
    for &p in ps {
        events.clear();
        let mut count = 0;
        for &q in ps {
            let v = q - p;
            if p == q {
                count += 1;
            } else if v.norm() <= d {
                let start = DiskEvent { v, end: false };
                let end = DiskEvent { v, end: true };
                count += usize::from(start.cmp_angle(&end, d).is_gt());
                events.extend([start, end]);
            }
        }
        events.sort_unstable_by(|a, b| a.cmp_angle(b, d).then(a.end.cmp(&b.end)));
        best = best.max(count);
        for e in &events {
            if e.end {
                count -= 1;
            } else {
                count += 1;
                best = best.max(count);
            }
        }
    }
    best
}

// Twice the center relative to the anchor is v ± rotate90(v) * sqrt((d - |v|²) / |v|²).
struct DiskEvent<T> {
    v: Complex<T>,
    end: bool,
}

impl<T> DiskEvent<T>
where
    T: Signed,
{
    fn sign(&self, a: T, b: T, d: T) -> Ordering {
        let u = self.v.norm();
        let b = if self.end { b } else { -b };
        let zero = T::zero();
        if u == d || b == zero {
            return a.cmp(&zero);
        }
        if a == zero || (a > zero) == (b > zero) {
            return b.cmp(&zero);
        }
        let order = (a * a * u).cmp(&(b * b * (d - u)));
        if a > zero { order } else { order.reverse() }
    }

    fn lower_half(&self, d: T) -> bool {
        self.sign(self.v.im, self.v.re, d)
            .then_with(|| self.sign(self.v.re, -self.v.im, d))
            .is_lt()
    }

    fn cmp_angle(&self, other: &Self, d: T) -> Ordering {
        self.lower_half(d).cmp(&other.lower_half(d)).then_with(|| {
            // On each semicircle about w, the projection onto w is monotone.
            // If the centers lie on opposite sides, compare with the antipode.
            let w = other.v;
            let cross = w.cross(self.v);
            let dot = w.dot(self.v);
            let side = self.sign(cross, dot, d);
            let flip = if other.end {
                side.is_lt()
            } else {
                side.is_gt()
            };
            let offset = if flip { w.norm() } else { -w.norm() };
            let order = self.sign(dot + offset, -cross, d);
            if other.end { order.reverse() } else { order }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::{
        Xorshift,
        testutil::{for_float, integer_cases},
    };

    type P = Complex<f64>;

    #[test]
    fn test_disk_coverage() {
        for_float!(|f, _value, _tol| {
            for k in integer_cases(1..=10000i32) {
                let p = |x, y| Complex::new(f(f64::from(k * x) / 10.), f(f64::from(k * y) / 10.));
                let ps = [p(7, 7), p(7, 7), p(10, 11), p(13, 15)];
                for (r, n) in [(0., 2), (2.5, 3), (5., 4)] {
                    assert_eq!(max_points_in_disk(&ps, f(r * f64::from(k) / 10.)), n);
                }
            }
        });
        let mut rng = Xorshift::default();
        for n in 0..=24 {
            for radius in [0.0, 1.0, 2.5, 5.0] {
                let ps: Vec<_> = (0..n)
                    .map(|_| P::new(rng.rand(9) as f64, rng.rand(9) as f64))
                    .collect();
                let mut expected = 0;
                let mut check = |center: P| {
                    expected = expected.max(
                        ps.iter()
                            .filter(|&&p| (p - center).norm() <= radius * radius + 1e-9)
                            .count(),
                    );
                };
                for &a in &ps {
                    check(a);
                    for &b in &ps {
                        let v = b - a;
                        if v.norm() > 0. && v.norm() <= 4. * radius * radius {
                            let offset = v.rotate90() * (radius * radius / v.norm() - 0.25).sqrt();
                            check((a + b) * 0.5 + offset);
                        }
                    }
                }
                let grid: Vec<_> = ps.iter().map(|z| z.map(|x| (2.0 * x) as i64)).collect();
                assert_eq!(
                    max_points_in_disk_integer(&grid, (2.0 * radius) as i64),
                    expected,
                    "{ps:?} {radius}"
                );
                assert_eq!(max_points_in_disk(&ps, radius), expected, "{ps:?} {radius}");
            }
        }
    }
}
