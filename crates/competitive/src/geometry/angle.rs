use super::{ApproxOrd, Complex, Float, Zero};
use std::{
    cmp::Reverse,
    ops::{Add, Mul, Neg, Sub},
};

/// Intersection of two closed counterclockwise arcs shorter than π, modulo 2π.
pub fn angle_intersection<T>(a: (T, T), b: (T, T)) -> Option<(T, T)>
where
    T: Float + ApproxOrd,
{
    let len = (a.1 - a.0).rem_euclid(T::TAU);
    let offset = (b.0 - a.0 + T::PI).rem_euclid(T::TAU) - T::PI;
    let l = offset.max(T::zero());
    let r = (offset + (b.1 - b.0).rem_euclid(T::TAU)).min(len);
    match l.approx_cmp_with_terms(&r, || [l, r, T::PI, a.0, b.0]) {
        std::cmp::Ordering::Greater => None,
        std::cmp::Ordering::Equal => {
            let p = (a.0 + l).rem_euclid(T::TAU);
            Some((p, p))
        }
        std::cmp::Ordering::Less => {
            Some(((a.0 + l).rem_euclid(T::TAU), (a.0 + r).rem_euclid(T::TAU)))
        }
    }
}

pub fn max_collinear_count<T>(ps: &[Complex<T>]) -> usize
where
    T: Copy + Ord + Zero + Sub<Output = T> + Mul<Output = T>,
{
    let mut best = 0;
    let mut dirs = Vec::new();
    for (i, &p) in ps.iter().enumerate() {
        dirs.clear();
        let mut same = 1;
        for &q in &ps[i + 1..] {
            if q == p {
                same += 1;
            } else {
                dirs.push(if q > p { q - p } else { p - q });
            }
        }
        dirs.sort_unstable_by(|&a, &b| a.cmp_by_arg(b));
        let longest = dirs
            .chunk_by(|&a, &b| a.cross(b) == T::zero())
            .map(<[_]>::len)
            .max()
            .unwrap_or(0);
        best = best.max(same + longest);
    }
    best
}

/// Directed edges in argument order. Equal directions cannot be chained in this order.
pub fn directed_edges_by_angle<T>(ps: &[Complex<T>]) -> Vec<(usize, usize)>
where
    T: Copy + Ord + Zero + Sub<Output = T> + Add<Output = T> + Mul<Output = T>,
{
    let mut edges = directed_edges(ps);
    edges.sort_unstable_by(|&(i, j), &(k, l)| {
        let d = ps[j] - ps[i];
        d.cmp_by_arg(ps[l] - ps[k])
            .then_with(|| (ps[l] - ps[j]).dot(d).cmp(&T::zero()))
    });
    edges
}

/// Increasing projection order just after -π, followed by adjacent swaps for one turn.
pub fn projection_order_swaps<T>(ps: &[Complex<T>]) -> (Vec<usize>, Vec<(usize, usize)>)
where
    T: Copy + Ord + Zero + Sub<Output = T> + Mul<Output = T> + Add<Output = T> + Neg<Output = T>,
{
    let mut order: Vec<_> = (0..ps.len()).collect();
    order.sort_by_key(|&i| Reverse(ps[i]));
    let mut swaps = directed_edges(ps);
    swaps.sort_unstable_by(|&(i, j), &(k, l)| {
        let d = ps[j] - ps[i];
        let n = d.rotate90();
        n.cmp_by_arg((ps[l] - ps[k]).rotate90()).then_with(|| {
            let delta = ps[i] - ps[k];
            (
                delta.dot(n),
                (ps[j] - ps[l]).dot(d),
                delta.dot(d),
                Reverse(i),
                j,
            )
                .cmp(&(T::zero(), T::zero(), T::zero(), Reverse(k), l))
        })
    });
    (order, swaps)
}

/// Maximum squared length and the selected indices.
/// For integers, squared lengths of subset sums must fit in T.
pub fn max_squared_norm_subset_sum<T>(ps: &[Complex<T>]) -> (T, Vec<usize>)
where
    T: Copy + Ord + Zero + Sub<Output = T> + Mul<Output = T> + Add<Output = T> + Neg<Output = T>,
{
    let mut events = Vec::with_capacity(2 * ps.len());
    let mut sum: Complex<T> = Complex::zero();
    for (i, &p) in ps.iter().enumerate() {
        if p == Complex::zero() {
            continue;
        }
        if p < Complex::zero() {
            sum += p;
        }
        events.extend([(-p.rotate90(), i, true), (p.rotate90(), i, false)]);
    }
    events.sort_unstable_by(|a, b| a.0.cmp_by_arg(b.0));
    let mut best = sum.norm();
    let mut end = 0;
    for (k, &(_, i, add)) in events.iter().enumerate() {
        sum += if add { ps[i] } else { -ps[i] };
        if sum.norm() > best {
            best = sum.norm();
            end = k + 1;
        }
    }
    let mut chosen: Vec<_> = ps.iter().map(|&p| p < Complex::zero()).collect();
    for &(_, i, add) in &events[..end] {
        chosen[i] = add;
    }
    (best, (0..ps.len()).filter(|&i| chosen[i]).collect())
}

fn directed_edges<T>(ps: &[Complex<T>]) -> Vec<(usize, usize)>
where
    T: PartialEq,
{
    let mut edges = Vec::new();
    for (i, a) in ps.iter().enumerate() {
        for (j, b) in ps.iter().enumerate() {
            if a != b {
                edges.push((i, j));
            }
        }
    }
    edges
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::{Xorshift, testutil::exhaustive_sequences};

    type P = Complex<i64>;

    #[test]
    fn test_arcs() {
        use crate::tools::testutil::for_float;
        for_float!(|f, value, _tol| {
            let unit = std::f64::consts::TAU / 12.0;
            for i in 0..12 {
                for j in 0..12 {
                    for a in 1..6 {
                        for b in 1..6 {
                            let arc = angle_intersection(
                                (f(i as f64 * unit), f((i as f64 + a as f64 + 0.1) * unit)),
                                (f(j as f64 * unit), f((j as f64 + b as f64 + 0.1) * unit)),
                            );
                            for k in 0..12 {
                                let x = (k as f64 + 0.05) * unit;
                                let inside = arc.is_some_and(|(l, r)| {
                                    (x - value(l)).rem_euclid(std::f64::consts::TAU)
                                        <= (value(r) - value(l)).rem_euclid(std::f64::consts::TAU)
                                });
                                assert_eq!(
                                    inside,
                                    (k + 12 - i) % 12 <= a && (k + 12 - j) % 12 <= b
                                );
                            }
                        }
                    }
                }
            }
        });
    }

    #[test]
    fn test_directions() {
        let mut rng = Xorshift::default();
        for n in 0..=32 {
            let ps: Vec<_> = (0..n)
                .map(|_| P::new(rng.rand(9) as i64 - 4, rng.rand(9) as i64 - 4))
                .collect();
            let mut expected = 0;
            for &p in &ps {
                for &q in &ps {
                    let count = ps
                        .iter()
                        .filter(|&&x| {
                            if p == q {
                                x == p
                            } else {
                                (q - p).cross(x - p) == 0
                            }
                        })
                        .count();
                    expected = expected.max(count);
                }
            }
            assert_eq!(max_collinear_count(&ps), expected);
            let shifted: Vec<_> = ps.iter().map(|&p| p + P::new(i64::MIN + 4, 0)).collect();
            let edges = directed_edges_by_angle(&shifted);
            let angle = |v: P| v.map(|x| x as f64).angle();
            let mut last = vec![f64::NEG_INFINITY; n];
            let mut prev = f64::NEG_INFINITY;
            for &(i, j) in &edges {
                let a = angle(ps[j] - ps[i]);
                assert!(a >= prev);
                assert!(last[i] < a);
                prev = a;
                last[j] = a;
            }
            let (initial, swaps) = projection_order_swaps(&shifted);
            let mut order = initial.clone();
            assert_eq!(swaps.len(), edges.len());
            for (i, j) in swaps {
                let k = order.iter().position(|&x| x == i).unwrap();
                assert_eq!(order[k + 1], j);
                let d = (ps[j] - ps[i]).rotate90();
                assert!(order.windows(2).all(|w| ps[w[0]].dot(d) <= ps[w[1]].dot(d)));
                order.swap(k, k + 1);
            }
            assert_eq!(order, initial);
        }
    }

    #[test]
    fn test_subset_sum_norm() {
        let grid: Vec<_> = (-1..=1)
            .flat_map(|x| (-1..=1).map(move |y| P::new(x, y)))
            .collect();
        for ps in exhaustive_sequences(grid, 0..=5) {
            let (best, ids) = max_squared_norm_subset_sum(&ps);
            assert!(ids.windows(2).all(|w| w[0] < w[1]));
            let narrow: Vec<_> = ps.iter().map(|p| p.map(|x| x as i8)).collect();
            assert_eq!(i64::from(max_squared_norm_subset_sum(&narrow).0), best);
            assert_eq!(best, ids.into_iter().map(|i| ps[i]).sum::<P>().norm());
            let expected = (0..1 << ps.len())
                .map(|mask| {
                    (0..ps.len())
                        .filter(|&i| mask >> i & 1 != 0)
                        .map(|i| ps[i])
                        .sum::<P>()
                        .norm()
                })
                .max()
                .unwrap();
            assert_eq!(best, expected);
        }
    }

    #[test]
    fn closed_arcs() {
        use crate::tools::testutil::for_float;
        for_float!(|f, value, tol| {
            for i in -100..=100 {
                let a = i as f64 / 10.;
                let b = a + 0.3;
                let c = b + 0.5;
                let arc = angle_intersection((f(a), f(b)), (f(b), f(c))).unwrap();
                for x in [arc.0, arc.1] {
                    assert!((value(x) - b).sin().abs() <= tol);
                }
                assert!(angle_intersection((f(a), f(b)), (f(b + 0.01), f(c))).is_none());
            }
        });
    }
}
