use super::{
    CONCAVE_NAIVE_CUTOFF, IntBase, Signed, Unsigned, Zero, assert_finite,
    convex::{first_true, slopes_ordered},
    min_plus_convolution_naive, output_len,
};

/// Computes convolution when one finite input is concave using offline envelopes.
///
/// The running time is `O((n + m) log(n + m))`. The arbitrary input may
/// contain `T::maximum()`.
///
/// # Panics
///
/// Panics unless at least one input is finite and concave.
pub fn min_plus_convolution_concave_envelope<T>(a: &[T], b: &[T]) -> Vec<T>
where
    T: Signed,
{
    let len = output_len(a.len(), b.len());
    if len == 0 {
        return Vec::new();
    }
    let (arbitrary, concave) = if !b.contains(&T::maximum()) && is_concave(b) {
        (a, b)
    } else if !a.contains(&T::maximum()) && is_concave(a) {
        (b, a)
    } else {
        panic!("at least one min-plus convolution input must be finite and concave")
    };
    if use_naive(arbitrary.len(), concave.len()) {
        min_plus_convolution_naive(arbitrary, concave)
    } else {
        concave_envelope(arbitrary, concave)
    }
}

pub(super) fn use_naive(arbitrary: usize, concave: usize) -> bool {
    concave <= CONCAVE_NAIVE_CUTOFF || arbitrary <= 2
}

pub(super) fn concave_envelope<T>(arbitrary: &[T], concave: &[T]) -> Vec<T>
where
    T: Signed,
{
    let n = concave.len();
    let mut result = vec![T::maximum(); output_len(arbitrary.len(), n)];
    let mut envelope = ConcaveEnvelope {
        kernel: concave,
        stack: Vec::new(),
        ranks: None,
    };
    for (block, values) in arbitrary.chunks(n).enumerate() {
        let output = &mut result[block * n..][..n + values.len() - 1];
        envelope.sweep::<false>(values, &mut output[..n]);
        envelope.sweep::<true>(values, &mut output[n..]);
    }
    result
}

/// Computes convolution of two concave inputs from antidiagonal endpoints.
///
/// The running time is `O(n + m)`.
///
/// # Panics
///
/// Panics unless both inputs are finite and concave.
pub fn min_plus_convolution_concave_both<T>(a: &[T], b: &[T]) -> Vec<T>
where
    T: Signed,
{
    let len = output_len(a.len(), b.len());
    if len == 0 {
        return Vec::new();
    }
    assert_finite(a);
    assert_finite(b);
    assert!(
        is_concave(a) && is_concave(b),
        "both inputs must be concave"
    );
    concave_both(a, b)
}

pub(super) fn concave_both<T>(a: &[T], b: &[T]) -> Vec<T>
where
    T: Signed,
{
    let len = output_len(a.len(), b.len());
    let mut result = Vec::with_capacity(len);
    for output in 0..len {
        let first = output.saturating_sub(b.len() - 1);
        let last = output.min(a.len() - 1);
        result.push((a[first] + b[output - first]).min(a[last] + b[output - last]));
    }
    result
}

fn is_concave<T>(values: &[T]) -> bool
where
    T: Signed,
{
    slopes_ordered(values, |left, right| left >= right)
}

#[derive(Clone, Copy)]
struct Shift<T> {
    column: usize,
    bias: T,
    end: usize,
}

struct ConcaveEnvelope<'a, T>
where
    T: Signed,
{
    kernel: &'a [T],
    stack: Vec<Shift<T>>,
    ranks: Option<SlopeRanks<T>>,
}

impl<T> ConcaveEnvelope<'_, T>
where
    T: Signed,
{
    /// At each row, the newest shift wins a prefix of the remaining rows.
    /// Reversing both coordinates gives the same invariant past the end of a block.
    fn sweep<const REVERSE: bool>(&mut self, values: &[T], output: &mut [T]) {
        let len = output.len();
        let count = len.min(values.len());
        let at = |row| values[oriented::<REVERSE>(values.len(), row, 1)];
        let Some(first) = (0..count).find(|&row| !at(row).is_maximum()) else {
            return;
        };
        let joining = self.kernel[oriented::<REVERSE>(self.kernel.len(), 0, 1)];
        let mut top = Shift {
            column: first,
            bias: at(first),
            end: len,
        };
        let dest = &mut output[oriented::<REVERSE>(len, first, 1)];
        *dest = (*dest).min(joining + top.bias);
        self.stack.clear();
        let mut wide = 0;
        for row in first + 1..count {
            if top.end == row {
                top = self.stack.pop().unwrap();
            }
            let current = self.value::<REVERSE>(row, top);
            let bias = at(row);
            let best = if !bias.is_maximum() && joining + bias <= current {
                let mut shift = Shift {
                    column: row,
                    bias,
                    end: len,
                };
                let mut lo = row;
                loop {
                    let last = top.end - 1;
                    if self.value::<REVERSE>(last, shift) > self.value::<REVERSE>(last, top) {
                        self.stack.push(top);
                        shift.end = self.crossing::<REVERSE>(shift, top, lo, last, &mut wide);
                        break;
                    }
                    lo = last;
                    let Some(previous) = self.stack.pop() else {
                        break;
                    };
                    top = previous;
                }
                top = shift;
                joining + bias
            } else {
                current
            };
            let dest = &mut output[oriented::<REVERSE>(len, row, 1)];
            *dest = (*dest).min(best);
        }
        let mut row = count;
        for shift in std::iter::once(top).chain(self.stack.drain(..).rev()) {
            if row < shift.end {
                // Only the forward sweep can have rows left after the last insertion.
                for (dest, &v) in output[row..shift.end]
                    .iter_mut()
                    .zip(&self.kernel[row - shift.column..])
                {
                    *dest = (*dest).min(v + shift.bias);
                }
                row = shift.end;
            }
        }
    }

    fn value<const REVERSE: bool>(&self, row: usize, shift: Shift<T>) -> T {
        self.kernel[oriented::<REVERSE>(self.kernel.len(), row - shift.column, 1)] + shift.bias
    }

    fn crossing<const REVERSE: bool>(
        &mut self,
        new: Shift<T>,
        old: Shift<T>,
        mut lo: usize,
        mut hi: usize,
        wide: &mut usize,
    ) -> usize {
        let distance = new.column - old.column;
        if hi - lo > 32 && distance <= 64 {
            if self.ranks.is_none() {
                *wide += 1;
                if *wide == 64 {
                    self.ranks = Some(SlopeRanks::new(self.kernel));
                }
            }
            if let Some(ranks) = &self.ranks {
                let (low, high) =
                    ranks.crossing::<REVERSE>(new.bias, old.bias, distance, self.kernel.len() - 1);
                lo = lo.max(new.column + low.saturating_sub(distance));
                hi = hi.min(new.column.saturating_add(high));
            }
        }
        if hi - lo >= 8 {
            let window = |col| {
                let i = oriented::<REVERSE>(self.kernel.len(), lo - col, 8);
                &self.kernel[i..i + 8]
            };
            let wins: u8 = window(new.column)
                .iter()
                .zip(window(old.column))
                .map(|(&a, &b)| u8::from(a + new.bias <= b + old.bias))
                .sum();
            if wins < 8 {
                return lo + usize::from(wins);
            }
            lo += 7;
        }
        first_true(lo, hi, 1, |row| {
            self.value::<REVERSE>(row, new) > self.value::<REVERSE>(row, old)
        })
    }
}

fn oriented<const REVERSE: bool>(len: usize, start: usize, width: usize) -> usize {
    if REVERSE { len - start - width } else { start }
}

struct SlopeRanks<T>
where
    T: Signed,
{
    minimum: T,
    maximum: T,
    width: T::Unsigned,
    counts: Vec<usize>,
}

impl<T> SlopeRanks<T>
where
    T: Signed,
{
    fn new(a: &[T]) -> Self {
        let minimum = a[a.len() - 1] - a[a.len() - 2];
        let maximum = a[1] - a[0];
        let span = maximum.abs_diff(minimum);
        let shift = if span.is_zero() {
            0
        } else {
            span.ilog2().saturating_sub(12)
        };
        let mut ranks = Self {
            minimum,
            maximum,
            width: (T::one() + T::one()).unsigned().pow(shift),
            counts: Vec::new(),
        };
        ranks.counts.resize(ranks.bucket(maximum) + 2, 0);
        for w in a.windows(2) {
            let index = ranks.bucket(w[1] - w[0]);
            ranks.counts[index] += 1;
        }
        for i in (1..ranks.counts.len()).rev() {
            ranks.counts[i - 1] += ranks.counts[i];
        }
        ranks
    }

    fn bucket(&self, slope: T) -> usize {
        let delta = slope.abs_diff(self.minimum);
        let key = if self.width == T::one().unsigned() {
            delta
        } else {
            delta / self.width
        };
        // The bucket width leaves at most 13 significant bits.
        key.as_usize()
    }

    fn crossing<const REVERSE: bool>(
        &self,
        new: T,
        old: T,
        d: usize,
        length: usize,
    ) -> (usize, usize) {
        let gap = new.abs_diff(old);
        let distance = T::Unsigned::from_u8(d as u8);
        let magnitude = if new < old {
            gap / distance
        } else {
            gap.div_ceil(distance)
        };
        if magnitude > T::maximum().unsigned() {
            return (0, length);
        }
        let magnitude = magnitude.signed();
        let slope = if (new < old) != REVERSE {
            -magnitude
        } else {
            magnitude
        };
        if slope < self.minimum || slope > self.maximum {
            return (0, length);
        }
        let i = self.bucket(slope);
        // The sum of d consecutive slopes lies between d times the endpoint slopes.
        // A reversed sweep counts slopes <= -ceil(gap/d) in the original kernel.
        if self.width == T::one().unsigned() {
            let rank = self.counts[i + usize::from(REVERSE)];
            let rank = if REVERSE { length - rank } else { rank };
            (rank, rank)
        } else if REVERSE {
            (length - self.counts[i], length - self.counts[i + 1])
        } else {
            (self.counts[i + 1], self.counts[i])
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{math::min_plus_convolution::min_plus_convolution_naive, tools::Xorshift};

    #[test]
    fn test_concave_algorithms_randomly() {
        let mut rng = Xorshift::default();
        for _ in 0..1_000 {
            let arbitrary_len = rng.random(0..=4 * CONCAVE_NAIVE_CUTOFF);
            let concave_len = rng.random(0..=2 * CONCAVE_NAIVE_CUTOFF);
            let arbitrary: Vec<_> = (0..arbitrary_len)
                .map(|_| {
                    if rng.random(0_u64..8) == 0 {
                        i64::MAX
                    } else {
                        rng.random(-50_i64..=50)
                    }
                })
                .collect();
            let mut slopes: Vec<_> = rng
                .random_iter(-20_i64..=20)
                .take(concave_len.saturating_sub(1))
                .collect();
            slopes.sort_unstable_by(|a, b| b.cmp(a));
            let mut concave = Vec::with_capacity(concave_len);
            if concave_len != 0 {
                concave.push(rng.random(-50_i64..=50));
            }
            for slope in slopes {
                concave.push(concave[concave.len() - 1] + slope);
            }
            let other_len: usize = rng.random(0..=32);
            let mut slopes: Vec<_> = rng
                .random_iter(-20_i64..=20)
                .take(other_len.saturating_sub(1))
                .collect();
            slopes.sort_unstable_by(|a, b| b.cmp(a));
            let mut other = Vec::with_capacity(other_len);
            if other_len != 0 {
                other.push(rng.random(-50_i64..=50));
            }
            for slope in slopes {
                other.push(other[other.len() - 1] + slope);
            }
            assert_eq!(
                min_plus_convolution_concave_envelope(&arbitrary, &concave),
                min_plus_convolution_naive(&arbitrary, &concave)
            );
            assert_eq!(
                min_plus_convolution_concave_both(&concave, &other),
                min_plus_convolution_naive(&concave, &other)
            );
        }
        let constant = [1_000_000_000i32; 33];
        assert_eq!(
            min_plus_convolution_concave_envelope(&constant, &constant),
            [2_000_000_000; 65]
        );
        for (n, m) in [
            (1, 4097),
            (2, 4097),
            (4097, 1),
            (4097, 2),
            (31, 1025),
            (32, 1025),
            (33, 1025),
            (63, 511),
            (64, 511),
            (65, 511),
            (1024, 2051),
        ] {
            for scale in [1i64, 65537] {
                let kernel: Vec<_> = (0..n).map(|i| i * (2 * n - i) * scale).collect();
                let mut value = 0;
                let mut arbitrary: Vec<_> = (0..m)
                    .map(|_| {
                        value += rng.random(0..=2 * n * scale);
                        value
                    })
                    .collect();
                arbitrary[m / 3] = i64::MAX;
                for _ in 0..2 {
                    assert_eq!(
                        min_plus_convolution_concave_envelope(&arbitrary, &kernel),
                        min_plus_convolution_naive(&arbitrary, &kernel)
                    );
                    arbitrary.reverse();
                }
                if n == 1024 {
                    // The gap isolates the final two shifts after the slope table has been built.
                    arbitrary.truncate(n as usize);
                    arbitrary.resize(2 * n as usize, i64::MAX);
                    arbitrary.extend([0, (n + 1) * scale + 1]);
                    assert_eq!(
                        min_plus_convolution_concave_envelope(&arbitrary, &kernel),
                        min_plus_convolution_naive(&arbitrary, &kernel)
                    );
                }
            }
        }
    }

    #[test]
    fn test_concave_envelope_exhaustively() {
        let values = [-2_i64, 0, 3, i64::MAX];
        let mut inputs = vec![Vec::new()];
        for _ in 0..3 {
            let prefixes = inputs.clone();
            for prefix in prefixes {
                for &value in &values {
                    let mut input = prefix.clone();
                    input.push(value);
                    inputs.push(input);
                }
            }
        }
        inputs.sort();
        inputs.dedup();
        let concave: Vec<_> = inputs
            .iter()
            .filter(|input| !input.contains(&i64::MAX) && is_concave(input))
            .collect();
        for arbitrary in &inputs {
            for &structured in &concave {
                assert_eq!(
                    min_plus_convolution_concave_envelope(arbitrary, structured),
                    min_plus_convolution_naive(arbitrary, structured)
                );
            }
        }
    }
}
