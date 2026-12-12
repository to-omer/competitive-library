use super::BitSet;

/// Search relative to a half-open boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BitSearch {
    AtOrAfter,
    Before,
}

/// A fixed-length bitset with a 64-ary tree of nonempty words.
#[derive(Clone, Debug)]
pub struct DaryBitSet {
    len: usize,
    words: Vec<u64>,
    offsets: [usize; usize::BITS.div_ceil(6) as usize + 1],
    extrema: Vec<[usize; 2]>,
}

impl DaryBitSet {
    pub fn new(len: usize) -> Self {
        // The final offset marks the end of the highest level.
        let mut offsets = [0; usize::BITS.div_ceil(6) as usize + 1];
        let mut size = 0;
        let mut count = len.div_ceil(64);
        for (level, offset) in offsets.iter_mut().enumerate() {
            *offset = size;
            size += count;
            count = if count == 1 && level + 1 >= Self::CACHE_LEVEL {
                0
            } else {
                count.div_ceil(64)
            };
        }
        Self {
            len,
            words: vec![0; size],
            offsets,
            extrema: vec![[usize::MAX, 0]; len.div_ceil(1 << (6 * Self::CACHE_LEVEL))],
        }
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn get(&self, index: usize) -> bool {
        assert!(index < self.len);
        self.words[index / 64] >> (index % 64) & 1 != 0
    }

    pub fn set(&mut self, index: usize, value: bool) {
        assert!(index < self.len);
        let mut child = index;
        for &offset in &self.offsets {
            if offset == self.words.len() {
                break;
            }
            let word = &mut self.words[offset + child / 64];
            let was_empty = *word == 0;
            let shift = child % 64;
            *word = (*word & !(1 << shift)) | (u64::from(value) << shift);
            if was_empty == (*word == 0) {
                break;
            }
            child /= 64;
        }
        let block = index >> (6 * Self::CACHE_LEVEL);
        let [first, last] = self.extrema[block];
        if first < index && index < last {
            return;
        }
        if value {
            self.extrema[block] = [first.min(index), last.max(index)];
        } else if index == first || index == last {
            self.refresh(block);
        }
    }

    /// Returns the first set bit in `start..self.len()`.
    pub fn next_one(&self, start: usize) -> Option<usize> {
        self.find_one(start, BitSearch::AtOrAfter)
    }

    /// Returns the last set bit in `0..end`.
    pub fn prev_one(&self, end: usize) -> Option<usize> {
        self.find_one(end, BitSearch::Before)
    }

    /// Finds the first one in `bound..` or the last one in `..bound`.
    #[inline]
    pub fn find_one(&self, bound: usize, search: BitSearch) -> Option<usize> {
        let backward = search == BitSearch::Before;
        let mut index = bound.wrapping_sub(backward as usize);
        if index >= self.len {
            return None;
        }
        // Only the bottom level includes the starting bit. At higher levels
        // the current child has already been searched.
        let invert = u64::from(backward).wrapping_neg();
        let mut mask = (u64::MAX - u64::from(backward)).wrapping_shl(index as u32) ^ invert;
        let mut height = 0;
        macro_rules! probe {
            () => {{
                let bits = *self.words.get(self.offsets[height] + index / 64)? & mask;
                index /= 64;
                if bits != 0 {
                    index = index * 64 + Self::extreme(bits, backward);
                    let stop = if height >= Self::CACHE_LEVEL {
                        Self::CACHE_LEVEL
                    } else {
                        0
                    };
                    for &lower in self.offsets[stop..height].iter().rev() {
                        index = index * 64 + Self::extreme(self.words[lower + index], backward);
                    }
                    return Some(if stop == 0 {
                        index
                    } else {
                        self.extrema[index][backward as usize]
                    });
                }
                mask = (u64::MAX - u64::from(!backward)).wrapping_shl(index as u32) ^ invert;
                height += 1;
            }};
        }
        // Four levels cover up to 64^4 bits.
        probe!();
        probe!();
        probe!();
        probe!();
        loop {
            probe!();
        }
    }

    // For a nonempty block, either descent can stop here.
    const CACHE_LEVEL: usize = 2;

    fn refresh(&mut self, block: usize) {
        if self.words[self.offsets[Self::CACHE_LEVEL - 1] + block] == 0 {
            self.extrema[block] = [usize::MAX, 0];
            return;
        }
        let mut first = block;
        let mut last = block;
        for &offset in self.offsets[..Self::CACHE_LEVEL].iter().rev() {
            first = first * 64 + Self::extreme(self.words[offset + first], false);
            last = last * 64 + Self::extreme(self.words[offset + last], true);
        }
        self.extrema[block] = [first, last];
    }

    #[inline]
    fn extreme(bits: u64, backward: bool) -> usize {
        if backward {
            63 - bits.leading_zeros() as usize
        } else {
            bits.trailing_zeros() as usize
        }
    }
}

impl From<BitSet> for DaryBitSet {
    fn from(bits: BitSet) -> Self {
        let mut set = Self::new(bits.len());
        set.words[..bits.words().len()].copy_from_slice(bits.words());
        for level in set.offsets.windows(2) {
            let (lower, upper) = set.words.split_at_mut(level[1]);
            for (word, chunk) in upper.iter_mut().zip(lower[level[0]..].chunks(64)) {
                for (i, &child) in chunk.iter().enumerate() {
                    *word |= u64::from(child != 0) << i;
                }
            }
        }
        for block in 0..set.extrema.len() {
            set.refresh(block);
        }
        set
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::{Xorshift, testutil::sequence_cases};
    use std::collections::BTreeSet;

    #[test]
    fn test_dary_bitset() {
        let mut rng = Xorshift::default();
        let cases: Vec<_> = sequence_cases(&mut rng, 0u8..=1, 0..=4097).collect();
        for values in cases {
            let len = values.len();
            let mut bits = BitSet::new(len);
            let mut expected = BTreeSet::new();
            for (i, bit) in values.into_iter().enumerate() {
                if bit != 0 {
                    bits.set(i, true);
                    expected.insert(i);
                }
            }
            let mut set = DaryBitSet::from(bits);
            assert_eq!(set.len(), len);
            assert_eq!(set.is_empty(), len == 0);
            for step in 0..4096 {
                if len != 0 && step != 0 {
                    let i = match step % 4 {
                        0 => 0,
                        1 => len - 1,
                        _ => rng.random(0..len),
                    };
                    let value = rng.random(0u8..=1) != 0;
                    if value {
                        expected.insert(i);
                    } else {
                        expected.remove(&i);
                    }
                    set.set(i, value);
                    set.set(i, value);
                    assert_eq!(set.get(i), value);
                }
                for bound in [0, len, rng.random(0..=len)] {
                    assert_eq!(set.next_one(bound), expected.range(bound..).next().copied());
                    assert_eq!(
                        set.prev_one(bound),
                        expected.range(..bound).next_back().copied()
                    );
                }
            }
        }
        for height in 1..=4 {
            let boundary = 64usize.pow(height);
            for len in [boundary - 1, boundary, boundary + 1] {
                let mut set = DaryBitSet::new(len);
                assert_eq!(set.next_one(0), None);
                assert_eq!(set.prev_one(len), None);
                let last = len - 1;
                let mut bits = BitSet::new(len);
                bits.set(last, true);
                set = DaryBitSet::from(bits);
                assert_eq!(set.next_one(0), Some(last));
                set.set(0, true);
                assert_eq!(set.prev_one(last), Some(0));
                set.set(last - 1, true);
                set.set(last, false);
                assert_eq!(set.next_one(1), Some(last - 1));
                set.set(last - 1, false);
                assert_eq!(set.next_one(1), None);
                set.set(0, false);
                assert_eq!(set.prev_one(len), None);
                set.set(last, true);
                assert_eq!(set.next_one(0), Some(last));
            }
        }
    }
}
