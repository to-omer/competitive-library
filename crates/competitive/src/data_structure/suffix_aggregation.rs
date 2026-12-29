use super::{Idempotent, SemiGroup};
use std::{
    fmt::{self, Debug, Formatter},
    ops::Range,
};

/// Groups the nonempty suffixes into runs with equal folds.
/// Each push takes time proportional to the previous number of runs.
/// For gcd, bitwise OR and AND, this is at most the bit width plus one.
pub struct SuffixAggregation<S>
where
    S: SemiGroup,
{
    runs: Vec<(S::T, usize)>,
    len: usize,
}

impl<S> Clone for SuffixAggregation<S>
where
    S: SemiGroup,
{
    fn clone(&self) -> Self {
        Self {
            runs: self.runs.clone(),
            len: self.len,
        }
    }
}

impl<S> Debug for SuffixAggregation<S>
where
    S: SemiGroup<T: Debug>,
{
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.debug_struct("SuffixAggregation")
            .field("runs", &self.runs)
            .field("len", &self.len)
            .finish()
    }
}

impl<S> Default for SuffixAggregation<S>
where
    S: SemiGroup,
{
    fn default() -> Self {
        Self {
            runs: Vec::new(),
            len: 0,
        }
    }
}

impl<S> SuffixAggregation<S>
where
    S: SemiGroup<T: PartialEq> + Idempotent,
{
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn clear(&mut self) {
        self.runs.clear();
        self.len = 0;
    }

    pub fn push(&mut self, mut value: S::T) {
        let mut start = self.len;
        let mut write = 0;
        for i in 0..self.runs.len() {
            let (old, left) = &self.runs[i];
            // The shorter suffix is already a suffix of the longer one, so
            // idempotence lets us reuse its fold instead of the original value.
            let next = S::operate(old, &value);
            let left = *left;
            if next != value {
                self.runs[write] = (value, start);
                write += 1;
            }
            value = next;
            start = left;
        }
        self.runs.truncate(write);
        self.runs.push((value, start));
        self.len += 1;
    }

    /// Yields the fold and the range of left endpoints of each run, shortest suffixes first.
    pub fn segments(&self) -> impl ExactSizeIterator<Item = (&S::T, Range<usize>)> {
        let mut end = self.len;
        self.runs.iter().map(move |(value, start)| {
            let range = *start..end;
            end = *start;
            (value, range)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        algebra::{Associative, BitAndOperation, BitOrOperation, FirstOperation, Magma, Unital},
        define_monoid,
        math::gcd,
        tools::testutil::exhaustive_sequences,
    };

    define_monoid!(Gcd, u64, |x, y| gcd(*x, *y), 0);
    impl Idempotent for Gcd {}

    fn check<S>(a: &[S::T])
    where
        S: SemiGroup<T: PartialEq + Debug> + Idempotent,
    {
        let mut agg = SuffixAggregation::<S>::new();
        for (i, x) in a.iter().enumerate() {
            agg.push(x.clone());
            assert_eq!(agg.len(), i + 1);
            let mut end = i + 1;
            let mut previous = None;
            for (value, range) in agg.segments() {
                assert_eq!(range.end, end);
                assert!(!range.is_empty());
                assert_ne!(previous, Some(value));
                previous = Some(value);
                end = range.start;
                for l in range {
                    let expected = a[l..=i].iter().cloned().reduce(|x, y| S::operate(&x, &y));
                    assert_eq!(expected.as_ref(), Some(value));
                }
            }
            assert_eq!(end, 0);
        }
        agg.clear();
        assert!(agg.is_empty());
        assert_eq!(agg.segments().len(), 0);
    }

    #[test]
    fn suffixes() {
        let masks: Vec<_> = (0..64).map(|i| 1u64 << i).collect();
        let cases = exhaustive_sequences([0, 6, 10, 15, u64::MAX], 0..=6)
            .chain([masks.clone(), masks.iter().map(|x| !x).collect()]);
        for a in cases {
            check::<Gcd>(&a);
            check::<BitOrOperation<_>>(&a);
            check::<BitAndOperation<_>>(&a);
            check::<FirstOperation<_>>(&a.into_iter().map(Some).collect::<Vec<_>>());
        }
    }
}
