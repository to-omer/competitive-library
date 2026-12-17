use super::{Ccwable, EmptyAggActLazy, ImplicitAvlTree, LineSegment};
use std::collections::BTreeSet;

/// Reports up to limit intersecting pairs, including endpoint contacts and overlaps.
/// O((n + output) log² n) for integer coordinates.
/// Products of three coordinate differences and their sums must fit in T.
pub fn intersecting_segment_pairs<T>(
    segments: &[LineSegment<T>],
    limit: usize,
) -> Vec<(usize, usize)>
where
    T: Ccwable + Ord,
{
    if limit == 0 {
        return Vec::new();
    }
    let seg: Vec<_> = segments
        .iter()
        .map(LineSegment::ordered_endpoints)
        .collect();
    let mut events = Vec::new();
    for (i, &(a, b)) in seg.iter().enumerate() {
        if a.re == b.re {
            events.push((a.re, 1, a.im, i));
        } else {
            events.push((a.re, 0, a.im, i));
            events.push((b.re, 2, b.im, i));
        }
    }
    let side = |i: usize, p| {
        let (a, b) = seg[i];
        (b - a).cross(p - a)
    };
    events.sort_unstable();
    let mut xs: Vec<_> = events.iter().map(|e| e.0).collect();
    xs.dedup();
    let mut pending = vec![Vec::new(); xs.len()];
    let mut active = vec![false; seg.len()];
    let mut order = ImplicitAvlTree::<EmptyAggActLazy<usize>>::new();
    let mut out = Vec::new();
    let mut report = |i: usize, j: usize| {
        out.push((i.min(j), i.max(j)));
        out.len() == limit
    };
    let cmp = |i: usize, j: usize, x: T| {
        let (a, b) = (seg[i], seg[j]);
        let (u, v) = (a.1 - a.0, b.1 - b.0);
        let diff = (a.0.im - b.0.im) * u.re * v.re + (x - a.0.re) * u.im * v.re
            - (x - b.0.re) * v.im * u.re;
        diff.cmp(&T::zero())
            .then_with(|| v.cross(u).cmp(&T::zero()))
            .then(i.cmp(&j))
    };
    let mut at = 0;
    for (t, &x) in xs.iter().enumerate() {
        let mut swaps = Vec::new();
        for i in std::mem::take(&mut pending[t]) {
            if active[i] {
                swaps.push(position(&mut order, |j| cmp(j, i, xs[t - 1]).is_lt()));
            }
        }
        // Between endpoint abscissas no segment starts or ends. Each inversion
        // is one intersection, so swaps need not be ordered by rational x.
        let mut schedule = |order: &mut ImplicitAvlTree<EmptyAggActLazy<usize>>,
                            k: usize,
                            swaps: &mut Vec<usize>| {
            if k + 1 >= order.len() {
                return;
            }
            let (i, j) = (*order.get(k).unwrap(), *order.get(k + 1).unwrap());
            if cmp(i, j, x).is_gt() {
                swaps.push(k);
                return;
            }
            let end = seg[i].1.re.min(seg[j].1.re);
            if cmp(i, j, end).is_gt() {
                let next = t + 1 + xs[t + 1..].partition_point(|&v| cmp(i, j, v).is_lt());
                pending[next].push(i);
            }
        };
        while let Some(k) = swaps.pop() {
            if k + 1 >= order.len() {
                continue;
            }
            let (i, j) = (*order.get(k).unwrap(), *order.get(k + 1).unwrap());
            if cmp(i, j, x).is_le() {
                continue;
            }
            if report(i, j) {
                return out;
            }
            order.reverse(k..k + 2);
            if k > 0 {
                schedule(&mut order, k - 1, &mut swaps);
            }
            schedule(&mut order, k + 1, &mut swaps);
        }
        let mut vertical = BTreeSet::new();
        while at < events.len() && events[at].0 == x {
            let (_, kind, _, i) = events[at];
            at += 1;
            let s = seg[i];
            if kind != 2 {
                let mut k = position(&mut order, |j| side(j, s.0) > T::zero());
                let end = if kind == 0 { s.0 } else { s.1 };
                while let Some(&j) = order.get(k) {
                    if side(j, end) < T::zero() {
                        break;
                    }
                    if report(i, j) {
                        return out;
                    }
                    k += 1;
                }
            }
            if kind == 1 {
                while vertical.first().is_some_and(|&(y, _)| y < s.0.im) {
                    vertical.pop_first();
                }
                for &(_, j) in &vertical {
                    if report(i, j) {
                        return out;
                    }
                }
                vertical.insert((s.1.im, i));
                continue;
            }
            let k = position(&mut order, |j| cmp(j, i, x).is_lt());
            active[i] = kind == 0;
            if active[i] {
                order.insert(k, i);
                schedule(&mut order, k, &mut swaps);
            } else {
                order.remove(k);
            }
            if k > 0 {
                schedule(&mut order, k - 1, &mut swaps);
            }
        }
    }
    out
}

fn position(
    order: &mut ImplicitAvlTree<EmptyAggActLazy<usize>>,
    mut pred: impl FnMut(usize) -> bool,
) -> usize {
    let (mut l, mut r) = (0, order.len());
    while l < r {
        let m = (l + r) / 2;
        if pred(*order.get(m).unwrap()) {
            l = m + 1;
        } else {
            r = m;
        }
    }
    l
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{num::Complex, tools::Xorshift};

    type P = Complex<i64>;

    #[test]
    fn test_pairs() {
        let mut rng = Xorshift::default();
        for (n, kind) in (0..=80).flat_map(|n| (0..4).map(move |k| (n, k))) {
            let mut point = || P::new(rng.rand(5) as i64, rng.rand(5) as i64);
            let seg: Vec<_> = (0..n)
                .map(|i| {
                    let t = i as i64;
                    match kind {
                        0 => LineSegment::new(point(), point()),
                        1 => LineSegment::new(P::new(t, 1), P::new(-t, -1)),
                        2 => LineSegment::new(P::new(1, t % 3), P::new(1, t % 7)),
                        _ => LineSegment::new(P::new(t, 0), P::new(t, 0)),
                    }
                })
                .collect();
            let expected: BTreeSet<_> = (0..n)
                .flat_map(|i| (i + 1..n).map(move |j| (i, j)))
                .filter(|&(i, j)| crate::tools::testutil::segments_intersect(seg[i], seg[j]))
                .collect();
            for k in [0, 1, n, n * n] {
                let got = intersecting_segment_pairs(&seg, k);
                assert_eq!(got.len(), k.min(expected.len()));
                let set: BTreeSet<_> = got.iter().copied().collect();
                assert_eq!(got.len(), set.len());
                assert!(set.is_subset(&expected));
            }
        }
    }
}
