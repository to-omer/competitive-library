use super::{BinaryIndexedTree, Bounded, Complex, MinOperation};
use std::ops::{Add, Neg, Sub};

/// Returns (distance, target index) for each query, or None when there are no targets.
pub fn manhattan_nearest_neighbors<T>(
    queries: &[Complex<T>],
    targets: &[Complex<T>],
) -> Vec<Option<(T, usize)>>
where
    T: Copy + Ord + Bounded + Add<Output = T> + Sub<Output = T> + Neg<Output = T>,
{
    let mut answer = vec![None; queries.len()];
    let mut events = Vec::with_capacity(queries.len() + targets.len());
    let mut ys = Vec::with_capacity(targets.len());
    for sx in [false, true] {
        for sy in [false, true] {
            events.clear();
            ys.clear();
            for (is_query, points) in [(false, targets), (true, queries)] {
                for (i, p) in points.iter().enumerate() {
                    let x = if sx { -p.re } else { p.re };
                    let y = if sy { -p.im } else { p.im };
                    events.push((x, is_query, y, i));
                    if !is_query {
                        ys.push(y);
                    }
                }
            }
            ys.sort_unstable();
            ys.dedup();
            events.sort_unstable();
            let mut bit = BinaryIndexedTree::<MinOperation<(T, usize)>>::new(ys.len());
            for &(x, query, y, i) in &events {
                let k = ys.partition_point(|&b| b <= y);
                if query {
                    let (d, j) = bit.accumulate0(k);
                    if j != usize::MAX {
                        let candidate = (d + x + y, j);
                        if answer[i].is_none_or(|old| candidate < old) {
                            answer[i] = Some(candidate);
                        }
                    }
                } else {
                    bit.update(k - 1, (-x - y, i));
                }
            }
        }
    }
    answer
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::Xorshift;

    #[test]
    fn test_neighbors() {
        let mut rng = Xorshift::default();
        for n in 0..=60 {
            let mut points = |m| {
                (0..m)
                    .map(|_| Complex::new(rng.rand(31) as i64 - 15, rng.rand(31) as i64 - 15))
                    .collect::<Vec<_>>()
            };
            let a = points(100);
            let b = points(n);
            for (p, got) in a.iter().zip(manhattan_nearest_neighbors(&a, &b)) {
                let expected = b
                    .iter()
                    .enumerate()
                    .map(|(j, q)| ((p.re - q.re).abs() + (p.im - q.im).abs(), j))
                    .min();
                assert_eq!(got, expected);
            }
        }
    }
}
