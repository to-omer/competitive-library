use super::{CONVEX_NAIVE_CUTOFF, Signed, assert_finite, min_plus_convolution_naive, output_len};
use std::cmp::Ordering;

/// Computes convolution of two convex inputs by merging their slope sequences.
///
/// The running time is `O(n + m)`.
///
/// # Panics
///
/// Panics unless both inputs are finite and convex.
pub fn min_plus_convolution_convex_merge<T>(a: &[T], b: &[T]) -> Vec<T>
where
    T: Signed,
{
    if output_len(a.len(), b.len()) == 0 {
        return Vec::new();
    }
    assert_finite(a);
    assert_finite(b);
    assert!(is_convex(a) && is_convex(b), "both inputs must be convex");
    convex_merge(a, b)
}

/// Computes convolution when one input is convex using monotone divide and conquer.
///
/// # Panics
///
/// Panics unless both inputs are finite and at least one is convex.
pub fn min_plus_convolution_convex_divide_and_conquer<T>(a: &[T], b: &[T]) -> Vec<T>
where
    T: Signed,
{
    let len = output_len(a.len(), b.len());
    if len == 0 {
        return Vec::new();
    }
    assert_finite(a);
    assert_finite(b);
    let (arbitrary, convex) = orient_one_convex(a, b);
    convex_divide_and_conquer(arbitrary, convex)
}

/// Computes convolution when one input is convex using SMAWK in `O(n + m)`.
///
/// # Panics
///
/// Panics unless both inputs are finite and at least one is convex.
pub fn min_plus_convolution_convex_smawk<T>(a: &[T], b: &[T]) -> Vec<T>
where
    T: Signed,
{
    let len = output_len(a.len(), b.len());
    if len == 0 {
        return Vec::new();
    }
    assert_finite(a);
    assert_finite(b);
    let (arbitrary, convex) = orient_one_convex(a, b);
    convex_smawk(arbitrary, convex)
}

pub(super) fn convex_merge<T>(a: &[T], b: &[T]) -> Vec<T>
where
    T: Signed,
{
    let len = output_len(a.len(), b.len());
    let (mut i, mut j) = (0, 0);
    const BLOCK: usize = 16;
    let mut result = Vec::with_capacity(len);
    result.push(a[i] + b[j]);
    while i + 1 < a.len() && j + 1 < b.len() {
        let (x, y) = (&a[i..], &b[j..]);
        let steps = BLOCK.min(x.len() - 1).min(y.len() - 1);
        if steps == BLOCK {
            let take_a = x[4] - x[3] <= y[1] - y[0];
            if take_a || y[4] - y[3] <= x[1] - x[0] {
                let (run, other) = if take_a { (x, y) } else { (y, x) };
                let slope = other[1] - other[0];
                let end = first_true(4, run.len(), BLOCK - 4, |k| run[k] - run[k - 1] > slope);
                result.extend(run[1..end].iter().map(|&v| v + other[0]));
                if take_a {
                    i += end - 1;
                } else {
                    j += end - 1;
                }
                continue;
            }
            let (first, second) = if x[1] - x[0] <= y[1] - y[0] {
                (x, y)
            } else {
                (y, x)
            };
            let alternating = (1..=8).fold(true, |ok, k| {
                let slope = second[k] - second[k - 1];
                ok & (first[k] - first[k - 1] <= slope) & (slope <= first[k + 1] - first[k])
            });
            if alternating {
                result
                    .extend((1..=8).flat_map(|k| [first[k] + second[k - 1], first[k] + second[k]]));
                i += 8;
                j += 8;
                continue;
            }
        }
        for _ in 0..steps {
            if a[i + 1] - a[i] <= b[j + 1] - b[j] {
                i += 1;
            } else {
                j += 1;
            }
            result.push(a[i] + b[j]);
        }
    }
    result.extend(a[i + 1..].iter().map(|&value| value + b[j]));
    result.extend(b[j + 1..].iter().map(|&value| a[i] + value));
    result
}

pub(super) fn convex_divide_and_conquer<T>(arbitrary: &[T], convex: &[T]) -> Vec<T>
where
    T: Signed,
{
    let n = convex.len();
    let len = output_len(arbitrary.len(), n);
    let (short, long) = if arbitrary.len() < n {
        (arbitrary, convex)
    } else {
        (convex, arbitrary)
    };
    if let [first, second] = *short {
        let mut result = Vec::with_capacity(len);
        result.push(first + long[0]);
        result.extend(long.windows(2).map(|w| (first + w[1]).min(second + w[0])));
        result.push(second + long[long.len() - 1]);
        return result;
    }
    let ordered = if n == 1 || convex[n - 2] >= convex[n - 1] && arbitrary.is_sorted() {
        Some((convex, arbitrary))
    } else if convex[0] <= convex[1] && arbitrary.is_sorted_by(|x, y| x >= y) {
        Some((arbitrary, convex))
    } else {
        None
    };
    if let Some((decreasing, increasing)) = ordered {
        let mut result = Vec::with_capacity(len);
        result.extend(decreasing.iter().map(|&v| v + increasing[0]));
        let minimum = *decreasing.last().unwrap();
        result.extend(increasing[1..].iter().map(|&v| minimum + v));
        return result;
    }
    if use_naive(arbitrary.len(), n) {
        return min_plus_convolution_naive(arbitrary, convex);
    }
    let mut problem = ConvexSearch {
        arbitrary,
        convex,
        suffix: Vec::new(),
        columns: Vec::new(),
        envelope: Vec::new(),
    };
    let count = arbitrary.len().div_ceil(ConvexSearch::<T>::BLOCK);
    let mut blocks: Vec<_> = (0..count).collect();
    let mut result = Vec::with_capacity(len);
    problem.solve(&mut result, 0, len, &mut blocks);
    result
}

pub(super) fn use_naive(arbitrary: usize, convex: usize) -> bool {
    convex <= CONVEX_NAIVE_CUTOFF || arbitrary <= 2
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum MatrixValue<T> {
    Finite(T),
    Infinite,
}

impl<T> Ord for MatrixValue<T>
where
    T: Ord,
{
    fn cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Self::Finite(left), Self::Finite(right)) => left.cmp(right),
            (Self::Finite(_), Self::Infinite) => Ordering::Less,
            (Self::Infinite, Self::Finite(_)) => Ordering::Greater,
            (Self::Infinite, Self::Infinite) => Ordering::Equal,
        }
    }
}

impl<T> PartialOrd for MatrixValue<T>
where
    T: Ord,
{
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

fn smawk<T, F>(rows: usize, cols: usize, cost: &F) -> Vec<usize>
where
    T: Ord,
    F: Fn(usize, usize) -> T,
{
    fn solve<T, F>(rows: &[usize], cols: &[usize], cost: &F, argmins: &mut [usize])
    where
        T: Ord,
        F: Fn(usize, usize) -> T,
    {
        if rows.is_empty() {
            return;
        }
        let mut reduced = Vec::with_capacity(rows.len().min(cols.len()));
        for &col in cols {
            while let Some(&previous) = reduced.last() {
                let row = rows[reduced.len() - 1];
                if cost(row, col) <= cost(row, previous) {
                    reduced.pop();
                } else {
                    break;
                }
            }
            if reduced.len() < rows.len() {
                reduced.push(col);
            }
        }
        let odd_rows: Vec<_> = rows.iter().copied().skip(1).step_by(2).collect();
        solve(&odd_rows, &reduced, cost, argmins);
        let mut lower = 0;
        for row_position in (0..rows.len()).step_by(2) {
            let upper = if row_position + 1 < rows.len() {
                let target = argmins[rows[row_position + 1]];
                lower
                    + reduced[lower..]
                        .iter()
                        .position(|&col| col == target)
                        .expect("SMAWK odd-row minimum must remain in the reduced columns")
            } else {
                reduced.len() - 1
            };
            let row = rows[row_position];
            let mut best = lower;
            for position in lower + 1..=upper {
                if cost(row, reduced[position]) <= cost(row, reduced[best]) {
                    best = position;
                }
            }
            argmins[row] = reduced[best];
            lower = upper;
        }
    }

    let row_indices: Vec<_> = (0..rows).collect();
    let col_indices: Vec<_> = (0..cols).collect();
    let mut argmins = vec![0; rows];
    solve(&row_indices, &col_indices, cost, &mut argmins);
    argmins
}

fn convex_smawk<T>(arbitrary: &[T], convex: &[T]) -> Vec<T>
where
    T: Signed,
{
    let len = output_len(arbitrary.len(), convex.len());
    let cost = |row: usize, col: usize| {
        row.checked_sub(col)
            .filter(|&index| index < convex.len())
            .map_or(MatrixValue::Infinite, |index| {
                MatrixValue::Finite(arbitrary[col] + convex[index])
            })
    };
    let argmins = smawk(len, arbitrary.len(), &cost);
    argmins
        .into_iter()
        .enumerate()
        .map(|(row, col)| {
            row.checked_sub(col)
                .filter(|&index| index < convex.len())
                .map(|index| arbitrary[col] + convex[index])
                .expect("SMAWK minimum must be a valid convolution entry")
        })
        .collect()
}

fn orient_one_convex<'a, T>(a: &'a [T], b: &'a [T]) -> (&'a [T], &'a [T])
where
    T: Signed,
{
    if is_convex(b) {
        (a, b)
    } else if is_convex(a) {
        (b, a)
    } else {
        panic!("at least one min-plus convolution input must be convex")
    }
}

pub(super) fn is_convex<T>(values: &[T]) -> bool
where
    T: Signed,
{
    slopes_ordered(values, |left, right| left <= right)
}

pub(super) fn slopes_ordered<T>(values: &[T], ordered: impl Fn(T, T) -> bool) -> bool
where
    T: Signed,
{
    let n = values.len().saturating_sub(2);
    (0..n).step_by(128).all(|start| {
        let end = n.min(start + 128);
        values[start..end + 2]
            .windows(3)
            .fold(true, |valid, w| valid & ordered(w[1] - w[0], w[2] - w[1]))
    })
}

/// Returns the first true index in `lo + 1..hi`, or `hi` if none.
/// The predicate must be monotone, with `lo <= hi` and a positive `step`.
#[inline]
pub(super) fn first_true(
    mut lo: usize,
    mut hi: usize,
    mut step: usize,
    test: impl Fn(usize) -> bool,
) -> usize {
    while hi - lo > step {
        let probe = lo + step;
        if test(probe) {
            hi = probe;
            break;
        }
        lo = probe;
        step = step.saturating_mul(2);
    }
    while hi - lo > 1 {
        let mid = lo + (hi - lo) / 2;
        if test(mid) {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    hi
}

struct ConvexSearch<'a, T> {
    arbitrary: &'a [T],
    convex: &'a [T],
    suffix: Vec<(usize, T)>,
    columns: Vec<usize>,
    envelope: Vec<(usize, usize)>,
}

impl<T> ConvexSearch<'_, T>
where
    T: Signed,
{
    const BLOCK: usize = 64;

    fn solve(&mut self, result: &mut Vec<T>, row: usize, end: usize, blocks: &mut [usize]) {
        if blocks.len() <= 2 || end - row <= 2 * Self::BLOCK {
            let first = row.saturating_sub(self.convex.len() - 1);
            let stop = end.min(self.arbitrary.len());
            let columns = blocks.iter().flat_map(|&block| {
                (block * Self::BLOCK).max(first)..((block + 1) * Self::BLOCK).min(stop)
            });
            self.fill_envelope(result, row, end, columns);
            return;
        }
        let mid = (row / Self::BLOCK + (end - 1) / Self::BLOCK).div_ceil(2) * Self::BLOCK;
        let first = mid.saturating_sub(self.convex.len() - 1);
        let stop = blocks.partition_point(|&block| block * Self::BLOCK <= mid);
        let from = blocks[..stop].partition_point(|&block| (block + 1) * Self::BLOCK <= first);
        let mut before = from;
        let mut best = None;
        self.suffix.clear();
        // Among blocks meeting this diagonal, only prefix minima can win to the left
        // and suffix minima to the right. Off-diagonal blocks stay on their respective sides.
        for k in from..stop {
            let block = blocks[k];
            let start = block * Self::BLOCK;
            let lo = start.max(first);
            let hi = (start + Self::BLOCK).min(mid + 1).min(self.arbitrary.len());
            let a = &self.arbitrary[lo..hi];
            let b = &self.convex[mid + 1 - hi..=mid - lo];
            let value = a
                .iter()
                .zip(b.iter().rev())
                .map(|(&x, &y)| x + y)
                .min()
                .unwrap();
            if best.is_none_or(|v| value < v) {
                best = Some(value);
                blocks[before] = block;
                before += 1;
            }
            while self.suffix.last().is_some_and(|&(_, v)| v >= value) {
                self.suffix.pop();
            }
            self.suffix.push((block, value));
        }
        let right = stop - self.suffix.len();
        for (slot, &(block, _)) in blocks[right..stop].iter_mut().zip(&self.suffix) {
            *slot = block;
        }
        // Both lists can share the block attaining the minimum at mid.
        let saved = blocks[right];
        self.solve(result, row, mid, &mut blocks[..before]);
        blocks[right] = saved;
        self.solve(result, mid, end, &mut blocks[right..]);
    }

    fn fill_envelope(
        &mut self,
        result: &mut Vec<T>,
        row: usize,
        end: usize,
        input: impl Iterator<Item = usize>,
    ) {
        let n = self.convex.len();
        let last = end - 1;
        let value = |r: usize, col: usize| self.arbitrary[col] + self.convex[r - col];
        let columns = &mut self.columns;
        let envelope = &mut self.envelope;
        columns.clear();
        let mut low = None;
        // At the last row, an older, cheaper column also dominates at every earlier common row.
        for col in input {
            if last - col >= n {
                columns.push(col);
            } else {
                let v = value(last, col);
                if low.is_none_or(|best| v < best) {
                    low = Some(v);
                    columns.push(col);
                }
            }
        }
        columns.reverse();
        low = None;
        columns.retain(|&col| {
            if col > row {
                return true;
            }
            let v = value(row, col);
            if low.is_some_and(|best| best <= v) {
                return false;
            }
            low = Some(v);
            true
        });

        envelope.clear();
        for &col in columns.iter().rev() {
            let first = row.max(col);
            let mut start = first;
            while let Some(&(previous, from)) = envelope.last() {
                let lo = first.max(from);
                let stop = end.min(previous + n);
                if lo >= stop || value(lo, col) <= value(lo, previous) {
                    if first <= from {
                        envelope.pop();
                        continue;
                    }
                } else if value(stop - 1, col) > value(stop - 1, previous) {
                    start = stop;
                } else {
                    start = first_true(lo, stop - 1, 4, |r| value(r, col) <= value(r, previous));
                }
                break;
            }
            if start < end {
                envelope.push((col, start));
            }
        }
        for i in 0..envelope.len() {
            let (col, start) = envelope[i];
            let stop = envelope.get(i + 1).map_or(end, |&(_, r)| r);
            let bias = self.arbitrary[col];
            let values = &self.convex[start - col..stop - col];
            result.extend(values.iter().map(|&v| v + bias));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        math::min_plus_convolution::min_plus_convolution_naive,
        tools::{
            Xorshift,
            testutil::{exhaustive_sequences, sample_usize},
        },
    };

    #[test]
    fn test_convex_algorithms() {
        let mut rng = Xorshift::default();
        let inputs: Vec<_> = exhaustive_sequences([-2i64, 0, 3], 0..=6).collect();
        let convex: Vec<_> = inputs.iter().filter(|input| is_convex(input)).collect();
        let exhaustive = inputs
            .iter()
            .flat_map(|a| convex.iter().map(move |&b| (a.clone(), b.clone())));
        let mut random = Vec::new();
        // Check every pair of small lengths, then cross allocation boundaries.
        let mut lengths: Vec<_> = (0..=32)
            .flat_map(|n| (0..=32).map(move |m| (n, m)))
            .collect();
        for n in sample_usize(&mut rng, 32, 0..=512, 1000) {
            lengths.push((n, rng.random(0usize..=512)));
        }
        for n in [0, 1, 2, 15, 16, 17, 31, 32, 33, 127, 128, 129] {
            lengths.extend([(n, 1025), (1025, n)]);
        }
        for len in [8191, 8192, 8193, 16385] {
            lengths.push((len - 128, 129));
            lengths.push((129, len - 128));
        }
        for (n, m) in lengths {
            let arbitrary: Vec<_> = rng.random_iter(-1000..=1000).take(n).collect();
            let mut slopes: Vec<_> = rng
                .random_iter(-100i64..=100)
                .take(m.saturating_sub(1))
                .collect();
            slopes.sort_unstable();
            let mut structured = Vec::new();
            if m != 0 {
                structured.push(rng.random(-1000..=1000));
            }
            for slope in slopes {
                structured.push(structured.last().unwrap() + slope);
            }
            random.push((arbitrary, structured.clone()));
            let mut other: Vec<_> = rng
                .random_iter(-100i64..=100)
                .take(n.saturating_sub(1))
                .collect();
            other.sort_unstable();
            let mut convex = Vec::new();
            if n != 0 {
                convex.push(rng.random(-1000..=1000));
            }
            for slope in other {
                convex.push(convex.last().unwrap() + slope);
            }
            random.push((convex, structured));
        }
        for (a, b) in exhaustive.chain(random) {
            let expected = min_plus_convolution_naive(&a, &b);
            assert_eq!(
                min_plus_convolution_convex_divide_and_conquer(&a, &b),
                expected,
                "a={a:?}, b={b:?}"
            );
            assert_eq!(
                min_plus_convolution_convex_smawk(&a, &b),
                expected,
                "a={a:?}, b={b:?}"
            );
            if is_convex(&a) {
                assert_eq!(
                    min_plus_convolution_convex_merge(&a, &b),
                    expected,
                    "a={a:?}, b={b:?}"
                );
            }
        }
        let a = [1_000_000_000i32; 33];
        let b = [1_000_000_000; 17];
        assert_eq!(
            min_plus_convolution_convex_merge(&a, &b),
            [2_000_000_000; 49]
        );
        assert_eq!(
            min_plus_convolution_convex_divide_and_conquer(&a, &b),
            [2_000_000_000; 49]
        );
        for n in [15, 16, 17, 31, 32, 33, 129] {
            let a: Vec<i64> = (0..n).map(|i| i * i).collect();
            let b: Vec<i64> = (0..n + 2).map(|i| i * (i + 1)).collect();
            let expected = min_plus_convolution_naive(&a, &b);
            assert_eq!(min_plus_convolution_convex_merge(&a, &b), expected);
            assert_eq!(min_plus_convolution_convex_merge(&b, &a), expected);
        }
    }
}
