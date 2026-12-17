use super::{BinaryIndexedTree, Complex, MinOperation, Signed};
use std::ops::Range;

/// Closest original indices in each range. The spatial subdivision has O(log(coordinate span)) levels.
pub fn closest_pairs_in_ranges<T>(
    ps: &[Complex<T>],
    ranges: &[Range<usize>],
) -> Vec<Option<(usize, usize)>>
where
    T: Signed,
{
    let n = ps.len();
    let mut queries = vec![Vec::new(); n];
    let mut answers = vec![None; ranges.len()];
    for (q, r) in ranges.iter().enumerate() {
        if r.len() >= 2 {
            queries[r.end - 1].push((q, r.start));
        }
    }
    if n < 2 {
        return answers;
    }
    let mut nodes = Vec::with_capacity(2 * n);
    build(&mut ps.to_vec(), &mut nodes);
    let mut bit = BinaryIndexedTree::<MinOperation<(T, usize, usize)>>::new(n);
    let mut bound = vec![T::maximum(); n];
    let mut stack = Vec::new();
    for (i, &p) in ps.iter().enumerate() {
        stack.push(0);
        while let Some(k) = stack.pop() {
            let node = &mut nodes[k];
            let gap = |v: T, l: T, r: T| v.max(l) - v.min(r);
            let dx = gap(p.re, node.lo.re, node.hi.re);
            let dy = gap(p.im, node.lo.im, node.hi.im);
            let j = node.last;
            if dx == T::zero() && dy == T::zero() {
                node.last = i;
            } else if j == usize::MAX {
                continue;
            }
            let span = node.hi - node.lo;
            // Beyond the box diameter, any two old points in the box
            // already beat the new point. Only the latest one can matter.
            if dx.max(dy) >= span.re + span.im {
                if j != usize::MAX {
                    let d = (ps[j] - p).norm();
                    if d <= bound[j] {
                        bound[j] = d;
                        bit.update(n - 1 - j, (d, j, i));
                    }
                }
            } else {
                stack.push(k + 1);
                stack.push(node.right);
            }
        }
        for &(q, l) in &queries[i] {
            let (_, a, b) = bit.accumulate(n - 1 - l);
            answers[q] = Some((a, b));
        }
    }
    answers
}

struct RangeNode<T> {
    lo: Complex<T>,
    hi: Complex<T>,
    last: usize,
    right: usize,
}

fn build<T>(points: &mut [Complex<T>], nodes: &mut Vec<RangeNode<T>>)
where
    T: Signed,
{
    let (mut lo, mut hi) = (points[0], points[0]);
    for p in &points[1..] {
        lo.re = lo.re.min(p.re);
        lo.im = lo.im.min(p.im);
        hi.re = hi.re.max(p.re);
        hi.im = hi.im.max(p.im);
    }
    let k = nodes.len();
    nodes.push(RangeNode {
        lo,
        hi,
        last: usize::MAX,
        right: 0,
    });
    if lo == hi {
        return;
    }
    let span = hi - lo;
    let coord = |p: Complex<T>| if span.re >= span.im { p.re } else { p.im };
    let mid = coord(lo) + coord(span) / (T::one() + T::one());
    let mut m = 0;
    for i in 0..points.len() {
        if coord(points[i]) <= mid {
            points.swap(m, i);
            m += 1;
        }
    }
    build(&mut points[..m], nodes);
    nodes[k].right = nodes.len();
    build(&mut points[m..], nodes);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::Xorshift;

    #[test]
    fn test_ranges() {
        let mut rng = Xorshift::default();
        for n in 0..=45 {
            let mut ranges: Vec<_> = (0..=n).flat_map(|l| (l..=n).map(move |r| l..r)).collect();
            ranges.extend_from_within(..n);
            rng.shuffle(&mut ranges);
            for m in [1, 7, 20000] {
                let ps: Vec<_> = (0..n)
                    .map(|_| Complex::new(rng.rand(m) as i64 - 3, rng.rand(m) as i64 - 7))
                    .collect();
                for (r, got) in ranges.iter().zip(closest_pairs_in_ranges(&ps, &ranges)) {
                    let mut expected = None;
                    for i in r.clone() {
                        for j in i + 1..r.end {
                            let d = (ps[i] - ps[j]).norm();
                            expected = Some(expected.map_or(d, |e: i64| e.min(d)));
                        }
                    }
                    assert_eq!(
                        got.map(|(i, j)| {
                            assert!(i < j && r.contains(&i) && r.contains(&j));
                            (ps[i] - ps[j]).norm()
                        }),
                        expected
                    );
                }
            }
        }
    }

    #[test]
    fn near_type_limits() {
        use crate::tools::testutil::point_sets;
        for ps in point_sets() {
            let ranges: Vec<_> = (0..=ps.len()).flat_map(|i| [0..i, i..ps.len()]).collect();
            let distance =
                |i: usize, j: usize| (ps[i].map(i128::from) - ps[j].map(i128::from)).norm();
            let answers = closest_pairs_in_ranges(&ps, &ranges);
            assert_eq!(answers.len(), ranges.len());
            for (r, answer) in ranges.into_iter().zip(answers) {
                let expected = r
                    .clone()
                    .flat_map(|i| (r.start..i).map(move |j| distance(i, j)))
                    .min();
                assert_eq!(
                    answer.map(|(i, j)| {
                        assert!(i < j && r.contains(&i) && r.contains(&j));
                        distance(i, j)
                    }),
                    expected
                );
            }
        }
    }
}
