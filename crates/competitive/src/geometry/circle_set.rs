use super::{Ccwable, Circle, CircleRelation, Complex, Float};

/// Angles of the outward normals at the two endpoints, in radians.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CircleArc<T> {
    pub circle: usize,
    pub start: T,
    pub end: T,
}

/// Counterclockwise support arcs. Consecutive endpoints are joined by a tangent segment.
pub fn circle_convex_hull<T>(cs: &[Circle<T>]) -> Vec<CircleArc<T>>
where
    T: Float + Ccwable,
{
    fn envelope<T>(cs: &[Circle<T>], l: usize, r: usize) -> Vec<CircleArc<T>>
    where
        T: Float + Ccwable,
    {
        if r - l == 1 {
            return vec![CircleArc {
                circle: l,
                start: T::zero(),
                end: T::TAU,
            }];
        }
        let m = (l + r) / 2;
        let a = envelope(cs, l, m);
        let b = envelope(cs, m, r);
        let (mut i, mut j) = (0, 0);
        let mut out: Vec<CircleArc<T>> = Vec::new();
        while i < a.len() && j < b.len() {
            let (u, v) = (a[i], b[j]);
            let (p, q) = (cs[u.circle], cs[v.circle]);
            let d = p.center - q.center;
            let dr = q.radius - p.radius;
            let mut start = u.start.max(v.start);
            let end = u.end.min(v.end);
            let mut cuts = [end; 3];
            let overlap = d.norm().approx_cmp(&(dr * dr)).is_gt();
            if overlap {
                let t = (dr / d.abs()).acos();
                let angle = d.angle();
                for (cut, x) in cuts.iter_mut().zip([angle - t, angle + t]) {
                    let x = x.rem_euclid(T::TAU);
                    if start.approx_cmp(&x).is_lt() && x.approx_cmp(&end).is_lt() {
                        *cut = x;
                    }
                }
                if cuts[0] > cuts[1] {
                    cuts.swap(0, 1);
                }
            }
            for t in cuts {
                if t <= start {
                    continue;
                }
                let n = Complex::polar(T::one(), (start + t) / (T::one() + T::one()));
                let circle = if !overlap {
                    if dr > T::zero() { v.circle } else { u.circle }
                } else if d
                    .dot(n)
                    .approx_cmp_with_terms(&dr, || [d.re * n.re, d.im * n.im, dr])
                    .is_ge()
                {
                    u.circle
                } else {
                    v.circle
                };
                if let Some(last) = out.last_mut()
                    && last.circle == circle
                {
                    last.end = t;
                } else {
                    out.push(CircleArc {
                        circle,
                        start,
                        end: t,
                    });
                }
                start = t;
            }
            i += usize::from(u.end <= v.end);
            j += usize::from(v.end <= u.end);
        }
        out
    }
    if cs.is_empty() {
        return Vec::new();
    }
    let mut hull = envelope(cs, 0, cs.len());
    if hull.len() > 1 && hull[0].circle == hull.last().unwrap().circle {
        hull[0].start = hull.pop().unwrap().start - T::TAU;
    }
    hull
}

pub fn area_of_union_of_circles<T>(circles: &[Circle<T>]) -> T
where
    T: Ccwable + Float,
{
    let mut area = T::zero();
    let mut events = Vec::new();
    // Coincident copies must also be excluded when clipping the other circles.
    let mut distinct = Vec::new();
    for &c in circles {
        if !c.radius.approx_eq(&T::zero())
            && distinct
                .iter()
                .all(|b| c.relation(b) != CircleRelation::Coincident)
        {
            distinct.push(c);
        }
    }
    'circle: for (i, c) in distinct.iter().enumerate() {
        let r = c.radius;
        events.clear();
        let mut depth = 0;
        for (j, b) in distinct.iter().enumerate() {
            if i == j {
                continue;
            }
            let v = b.center - c.center;
            let d = v.abs();
            match c.relation(b) {
                CircleRelation::Intersecting => {}
                CircleRelation::Contained | CircleRelation::InternallyTangent if r < b.radius => {
                    continue 'circle;
                }
                _ => continue,
            }
            let delta = ((v.norm() + (r - b.radius) * (r + b.radius)) / ((d + d) * r))
                .clamp(-T::one(), T::one())
                .acos();
            let (start, end) = (
                (v.angle() - delta).rem_euclid(T::TAU),
                (v.angle() + delta).rem_euclid(T::TAU),
            );
            if start > end {
                depth += 1;
            }
            events.extend([(start, 1), (end, -1)]);
        }
        events.push((T::TAU, 0));
        events.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        let mut last = T::zero();
        for &(angle, change) in &events {
            if depth == 0 {
                let chord = Complex::polar(r, angle) - Complex::polar(r, last);
                area = area + (c.center - distinct[0].center).cross(chord) + r * r * (angle - last);
            }
            last = angle;
            depth += change;
        }
    }
    area / (T::one() + T::one())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{geometry::Approx, tools::Xorshift};

    type P = Complex<f64>;

    #[test]
    fn test_disk_union() {
        let cs = [
            Circle::new(P::new(0., 0.), 2.9),
            Circle::new(P::new(0.5, 1.2), 1.6),
        ];
        assert_eq!(
            Approx(area_of_union_of_circles(&cs)),
            Approx(std::f64::consts::PI * 2.9 * 2.9)
        );
        for k in 0..=6 {
            let x = 10f64.powi(k);
            let shift = P::new(x, -x);
            let cs = [
                Circle::new(
                    shift + P::new(2.0224392298543226, 4.259904602765689),
                    1.3877629023722144,
                ),
                Circle::new(
                    shift + P::new(-0.7470998523537582, 5.236569143316838),
                    1.5489393897656802,
                ),
            ];
            assert_eq!(
                Approx(area_of_union_of_circles(&cs)),
                Approx(std::f64::consts::PI * (cs[0].radius.powi(2) + cs[1].radius.powi(2)))
            );
        }
        use crate::geometry::interval_union_length;
        let mut rng = Xorshift::default();
        for n in 0..=10 {
            let mut circles: Vec<_> = (0..n)
                .map(|_| {
                    Circle::new(
                        P::new(rng.rand(6) as f64, rng.rand(6) as f64),
                        rng.rand(4) as f64,
                    )
                })
                .collect();
            if n == 1 {
                circles[0].radius = 1.0;
            } else if n > 1 {
                circles.push(circles[0]);
            }
            let mut expected = 0.0;
            for i in -3000..8000 {
                let x = (i as f64 + 0.5) / 1000.0;
                let mut sections: Vec<_> = circles
                    .iter()
                    .filter_map(|c| {
                        let h = c.radius.powi(2) - (x - c.center.re).powi(2);
                        (h > 0.0).then(|| (c.center.im - h.sqrt(), c.center.im + h.sqrt()))
                    })
                    .collect();
                expected += interval_union_length(&mut sections) / 1000.0;
            }
            assert!((area_of_union_of_circles(&circles) - expected).abs() < 0.001);
        }
    }

    #[test]
    fn test_circle_support() {
        let mut rng = Xorshift::default();
        for n in 0..=40 {
            let cs: Vec<_> = (0..n)
                .map(|_| {
                    Circle::new(
                        P::new(rng.rand(8) as f64, rng.rand(8) as f64),
                        rng.rand(5) as f64,
                    )
                })
                .collect();
            let mut cs = cs;
            if let Some(c) = cs.first().copied() {
                cs.push(c);
                rng.shuffle(&mut cs);
            }
            let arcs = circle_convex_hull(&cs);
            assert_eq!(arcs.is_empty(), n == 0);
            let mut angle = 0.;
            for (arc, next) in arcs.iter().zip(arcs.iter().cycle().skip(1)) {
                angle += arc.end - arc.start;
                for k in 0..=64 {
                    let t = arc.start + (arc.end - arc.start) * k as f64 / 64.;
                    let d = P::polar(1., t);
                    let value = |i: usize| cs[i].center.dot(d) + cs[i].radius;
                    assert!((0..n).all(|i| value(i) <= value(arc.circle) + 1e-8));
                    if k == 64 {
                        assert!(
                            (value(arc.circle) - value(next.circle)).abs() < 1e-8,
                            "{arc:?} {next:?} {cs:?}"
                        );
                    }
                }
            }
            if n > 0 {
                assert!((angle - std::f64::consts::TAU).abs() < 1e-8);
            }
        }
    }

    #[test]
    fn concentric_and_tangent_disks() {
        use crate::tools::testutil::{for_float, integer_cases};
        for_float!(|f, value, tol| {
            for k in integer_cases(1..=10000i32) {
                let s = f64::from(k) / 10.;
                let c = |x: f64, y: f64, r: f64| {
                    Circle::new(Complex::new(f(x * s), f(y * s)), f(s * r))
                };
                let a = c(0., 0., 5.);
                let b = c(6., 8., 5.);
                let mut cs = [a, a, c(0., 0., 2.), c(1.8, 2.4, 2.), b];
                for _ in 0..cs.len() {
                    let area = value(area_of_union_of_circles(&cs));
                    assert!((area / (s * s) - 50. * std::f64::consts::PI).abs() < 200. * tol);
                    let arcs = circle_convex_hull(&cs);
                    assert_eq!(arcs.len(), 2);
                    for arc in arcs {
                        assert!(
                            (value(arc.end - arc.start) - std::f64::consts::PI).abs() < tol * 10.
                        );
                        assert!(cs[arc.circle] == a || cs[arc.circle] == b);
                    }
                    cs.rotate_left(1);
                }
            }
        });
    }

    #[test]
    fn almost_repeated_disks() {
        for i in 1..=64 {
            let shift = i as f64 * 1e-7;
            let circle = |x| Circle::new(P::new(x, 0.), 1.);
            let mut cs = [circle(0.), circle(2.), circle(shift)];
            for _ in 0..3 {
                let area = area_of_union_of_circles(&cs);
                assert!((area - std::f64::consts::TAU).abs() <= shift);
                cs.rotate_left(1);
            }
        }
    }
}
