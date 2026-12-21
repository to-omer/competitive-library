use super::{BinaryRepr, Complex, Signed};
use std::iter;

/// Lower hull vertices of the lattice points in a convex epigraph, from p to x = right,
/// each paired with gcd(dx, dy) of the edge ending there (0 for p).
/// p must be the lowest lattice point of its column. slope(x, d) tests whether the boundary
/// slope at x is at least d.im/d.re for d.re > 0; any subgradient works at a corner.
/// Coordinates within twice the hull's extent from p must fit in T.
pub fn lower_lattice_hull<T>(
    mut p: Complex<T>,
    right: T,
    inside: impl Fn(Complex<T>) -> bool,
    slope: impl Fn(T, Complex<T>) -> bool,
) -> impl Iterator<Item = (Complex<T>, T)>
where
    T: Signed + BinaryRepr,
{
    let (zero, one) = (T::zero(), T::one());
    let east = Complex::new(one, zero);
    let up = Complex::new(zero, one);
    // Split at the lowest point one column ahead. Later slopes only increase,
    // so the downward search is needed at most once.
    let mut stack = if p.re < right && inside(p + east) {
        let first = run(p + east, -up, right, &inside) - p;
        vec![(first, up), (-up, first)]
    } else {
        vec![(east, up)]
    };
    iter::once((p, zero)).chain(iter::from_fn(move || {
        let base = p;
        if base.re >= right {
            return None;
        }
        // Adjacent directions u, w with cross(u, w) = 1 bracket the next edge.
        let (mut u, mut w) = loop {
            let (mut u, w) = stack.pop().unwrap();
            if w.re == zero {
                // Searching up from below base could double the step beyond the range of T.
                if u.im < zero && !inside(base + east) {
                    u = east;
                }
                break (u, w);
            }
            if w.re <= right - base.re && inside(base + w) {
                break (u, w);
            }
        };
        while let Some(next) = advance(base + w, u, right) {
            if inside(next) {
                // The tightened lower bound still holds after this edge.
                stack.push((u, w));
                w = run(next, u, right, &inside) - base;
            } else if w.re != zero && slope(next.re, w) {
                break;
            } else {
                u = run(next, w, right, |q| {
                    !inside(q) && (w.re == zero || !slope(q.re, w))
                }) - base;
            }
        }
        p = run(base + w, w, right, &inside);
        Some((p, (p.re - base.re) / w.re))
    }))
}

fn advance<T>(p: Complex<T>, d: Complex<T>, right: T) -> Option<Complex<T>>
where
    T: Signed,
{
    if d.re > right - p.re {
        return None;
    }
    // A rejected probe can lie beyond the representable ordinates.
    let overflow = if d.im < T::zero() {
        p.im < T::minimum() - d.im
    } else {
        p.im > T::maximum() - d.im
    };
    (!overflow).then(|| p + d)
}

/// Last point q + k*d up to x = right, with ok true for an initial interval of k.
fn run<T>(q: Complex<T>, d: Complex<T>, right: T, ok: impl Fn(Complex<T>) -> bool) -> Complex<T>
where
    T: Signed + BinaryRepr,
{
    let Some(mut end) = advance(q, d, right).filter(|&r| ok(r)) else {
        return q;
    };
    let mut step = d;
    let mut doubled = 0;
    while let Some(r) = advance(end, step, right)
        && ok(r)
    {
        end = r;
        step += step;
        doubled += 1;
    }
    for _ in 0..doubled {
        step = Complex::new(step.re >> 1, step.im >> 1);
        if let Some(r) = advance(end, step, right)
            && ok(r)
        {
            end = r;
        }
    }
    end
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{num::Unsigned, tools::Xorshift};

    #[test]
    fn test_lower_lattice_hull() {
        let mut rng = Xorshift::default();
        for len in 1..=256 {
            for m in [1, 7, 149, 65536] {
                for _ in 0..32 {
                    let left = rng.random(-8..8i64);
                    let mut values = vec![rng.random(-1000..1000i64)];
                    let mut slopes = vec![rng.random(-60..60i64)];
                    for i in 0..len {
                        values.push(values[i] + slopes[i]);
                        slopes.push(slopes[i] + rng.random(0..6i64));
                    }
                    let index = |x: i64| (x - left) as usize;
                    let inside = |q: Complex<i64>| q.im * m >= values[index(q.re)];
                    let slope = |x, d: Complex<i64>| slopes[index(x)] * d.re >= d.im * m;
                    let mut vertices: Vec<Complex<i64>> = vec![];
                    for (i, &v) in values[..len].iter().enumerate() {
                        let q = Complex::new(left + i as i64, -(-v).div_euclid(m));
                        while let [.., a, b] = vertices[..]
                            && (b - a).cross(q - b) <= 0
                        {
                            vertices.pop();
                        }
                        vertices.push(q);
                    }
                    let want: Vec<_> = (0..vertices.len())
                        .map(|i| {
                            let d = vertices[i] - vertices[i.saturating_sub(1)];
                            let steps = d.re.unsigned_abs().gcd(d.im.unsigned_abs());
                            (vertices[i], steps as i64)
                        })
                        .collect();
                    let right = left + len as i64 - 1;
                    let hull: Vec<_> =
                        lower_lattice_hull(vertices[0], right, inside, slope).collect();
                    assert_eq!(hull, want);
                }
            }
        }
        let zero = Complex::new(0, 0);
        let max = i64::MAX;
        for (inside, slope, end) in [
            (
                (|q: Complex<i64>| q.im >= 0) as fn(_) -> _,
                (|_, d: Complex<i64>| d.im <= 0) as fn(_, _) -> _,
                Complex::new(max, 0),
            ),
            (
                |q| q.im >= q.re,
                |_, d| d.im <= d.re,
                Complex::new(max, max),
            ),
            (
                |q| q.im >= -q.re,
                |_, d| d.im <= -d.re,
                Complex::new(max, -max),
            ),
        ] {
            let hull: Vec<_> = lower_lattice_hull(zero, max, inside, slope).collect();
            assert_eq!(hull, [(zero, 0), (end, max)]);
        }
        for heights in [
            &[i8::MIN, i8::MIN, i8::MIN + 1][..],
            &[64, -2, -1, 67],
            &[0, -64, 32],
        ] {
            let start = Complex::new(0, heights[0]);
            let right = heights.len() as i8 - 1;
            let inside = |q: Complex<i8>| q.im >= heights[q.re as usize];
            let slope = |x: i8, d: Complex<i8>| {
                let i = x.max(1) as usize;
                let dy = i16::from(heights[i]) - i16::from(heights[i - 1]);
                dy * i16::from(d.re) >= i16::from(d.im)
            };
            let hull: Vec<_> = lower_lattice_hull(start, right, inside, slope).collect();
            let want: Vec<_> = (0..=right)
                .map(|x| (Complex::new(x, heights[x as usize]), i8::from(x > 0)))
                .collect();
            assert_eq!(hull, want);
        }
    }
}
