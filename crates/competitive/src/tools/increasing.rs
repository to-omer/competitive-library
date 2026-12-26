use super::{FastOutput, FastPrint};
use std::{io::Write, ops::Range};

/// Prints increasing unsigned integers separated by spaces.
/// `values` must return the elements at the requested zero-based ranks.
pub struct Increasing<F> {
    len: usize,
    values: F,
}

impl<F, I> Increasing<F>
where
    F: Fn(Range<usize>) -> I,
    I: Iterator<Item = usize>,
{
    pub fn new(len: usize, values: F) -> Self {
        Self { len, values }
    }
}

impl<F, I> FastPrint for Increasing<F>
where
    F: Fn(Range<usize>) -> I,
    I: Iterator<Item = usize>,
{
    fn fast_print<W: Write>(&self, out: &mut FastOutput<W>) {
        if self.len == 0 {
            return;
        }
        // Equal widths avoid padding in words. Keep the last value for the
        // iterator so the trailing space of each block separates two values.
        let mut first = 0;
        let mut block = [0u32; 1024];
        for digits in 1..=9 {
            let cutoff = 10usize.pow(digits);
            let (mut lo, mut hi) = (first, self.len - 1);
            while lo < hi {
                let mid = lo + (hi - lo) / 2;
                if (self.values)(mid..mid + 1).next().unwrap() < cutoff {
                    lo = mid + 1;
                } else {
                    hi = mid;
                }
            }
            while first < lo {
                let end = first + (lo - first).min(block.len());
                let len = (self.values)(first..end).fold(0, |len, x| {
                    block[len] = x as u32;
                    len + 1
                });
                out.words(&block[..len]);
                first = end;
            }
        }
        usize::fast_print_iter((self.values)(first..self.len), out, b' ', true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn increasing() {
        let mut values: Vec<_> = (0..1024).collect();
        for k in 4..=8 {
            let start = 10usize.pow(k);
            values.extend(start - 1..start + 7001);
            values.extend((start + 7010..start + 9000).step_by(3));
        }
        values.extend([999_999_999, 1_000_000_000, usize::MAX]);
        for n in [0, 1, 5, 1024, 1025, 7006, values.len()] {
            let expected = values[..n]
                .iter()
                .map(usize::to_string)
                .collect::<Vec<_>>()
                .join(" ");
            for capacity in [32, 5999, 6000, 7001, 8192, 65536] {
                let mut actual = Vec::new();
                Increasing::new(n, |range: Range<usize>| values[range].iter().copied())
                    .fast_print(&mut FastOutput::with_capacity(capacity, &mut actual));
                assert_eq!(actual, expected.as_bytes());
            }
        }
    }
}
