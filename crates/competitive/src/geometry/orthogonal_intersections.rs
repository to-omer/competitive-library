use super::{AdditiveOperation, BinaryIndexedTree, LineSegment};

/// Counts intersecting horizontal-vertical pairs including endpoints.
pub fn count_orthogonal_intersections<T>(
    segments: impl IntoIterator<Item = LineSegment<T>>,
) -> usize
where
    T: Copy + Ord,
{
    let mut ys = Vec::new();
    let mut events = Vec::new();
    for LineSegment { p1: a, p2: b } in segments {
        if a.re == b.re {
            events.push((a.re, 1, a.im.min(b.im), a.im.max(b.im)));
        } else {
            ys.push(a.im);
            events.push((a.re.min(b.re), 0, a.im, a.im));
            events.push((a.re.max(b.re), 2, a.im, a.im));
        }
    }
    ys.sort_unstable();
    ys.dedup();
    events.sort_unstable();
    let mut active = BinaryIndexedTree::<AdditiveOperation<isize>>::new(ys.len());
    let mut count = 0;
    for (_, kind, a, b) in events {
        let i = ys.partition_point(|&y| y < a);
        if kind == 1 {
            let j = ys.partition_point(|&y| y <= b);
            count += active.fold(i, j) as usize;
        } else {
            active.update(i, if kind == 0 { 1 } else { -1 });
        }
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        num::Complex,
        tools::testutil::{exhaustive_sequences, integer_cases},
    };

    #[test]
    fn orthogonal_pairs() {
        for start in integer_cases(i8::MIN..=i8::MAX - 2) {
            let p = |x, y| Complex::new(start + x, start + y);
            let lines = (0i8..3).flat_map(|i| {
                [
                    LineSegment::new(p(i, 2), p(i, 0)),
                    LineSegment::new(p(0, i), p(2, i)),
                    LineSegment::new(p(i, 1), p(i, 1)),
                ]
            });
            for ss in exhaustive_sequences(lines, 0..=3) {
                let mut n = 0;
                for h in ss.iter().filter(|s| s.p1.re != s.p2.re) {
                    for v in ss.iter().filter(|s| s.p1.re == s.p2.re) {
                        n += usize::from((v.p2.im..=v.p1.im).contains(&h.p1.im));
                    }
                }
                assert_eq!(count_orthogonal_intersections(ss), n);
            }
        }
    }
}
