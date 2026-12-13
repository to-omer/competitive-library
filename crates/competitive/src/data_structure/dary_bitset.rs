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
    bits: BitSet,
    words: Vec<u64>,
    offsets: [usize; usize::BITS.div_ceil(6) as usize + 1],
    extrema: [Vec<[usize; 2]>; 2],
}

impl DaryBitSet {
    pub fn new(len: usize) -> Self {
        Self::init(BitSet::new(len))
    }

    pub fn len(&self) -> usize {
        self.bits.len()
    }

    pub fn is_empty(&self) -> bool {
        self.bits.is_empty()
    }

    pub fn get(&self, index: usize) -> bool {
        assert!(index < self.len());
        self.bits.words()[index / 64] >> (index % 64) & 1 != 0
    }

    #[inline]
    pub fn set(&mut self, index: usize, value: bool) {
        assert!(index < self.len());
        let word = &mut self.bits.words_mut()[index / 64];
        let shift = index % 64;
        let was_empty = *word == 0;
        *word = (*word & !(1 << shift)) | (u64::from(value) << shift);
        if was_empty != (*word == 0) {
            self.propagate(index / 64);
        }
        let block = index / Self::BLOCK_BITS;
        let [first, last] = self.extrema[0][block];
        if first < index && index < last {
            return;
        }
        let group = block / 64;
        if value {
            self.extrema[0][block] = [first.min(index), last.max(index)];
            let [start, end] = self.extrema[1][group];
            self.extrema[1][group] = [start.min(index), end.max(index)];
        } else if index == first || index == last {
            self.refresh(0, block);
            let [start, end] = self.extrema[1][group];
            if index == start || index == end {
                self.refresh(1, group);
            }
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
        if index >= self.len() {
            return None;
        }
        // The starting position survives when exclude_forward == backward.
        let mask = |pos: usize, exclude_forward: bool| {
            (u64::MAX - u64::from(exclude_forward)).wrapping_shl(pos as u32)
                ^ u64::from(backward).wrapping_neg()
        };
        let block = index / Self::BLOCK_BITS;
        let group = block / 64;
        let [start, end] = self.extrema[1][group];
        // Inside the group's extrema both answers exist. Outside, all its bits
        // lie on one side, so the mask can include or skip the whole group.
        if (index >= start) & (index <= end) {
            let word = index / 64;
            let local = self.bits.words()[word] & mask(index, backward);
            if local != 0 {
                return Some(word * 64 + Self::extreme(local, backward));
            }
            let others = self.words[self.offsets[0] + block] & mask(word, !backward);
            if others != 0 {
                let child = block * 64 + Self::extreme(others, backward);
                let bits = self.bits.words()[child];
                return Some(child * 64 + Self::extreme(bits, backward));
            }
            let bits = self.words[self.offsets[1] + group] & mask(block, !backward);
            let child = group * 64 + Self::extreme(bits, backward);
            return Some(self.extrema[0][child][backward as usize]);
        }
        let groups = &self.extrema[1];
        let mut candidates = mask(group, index > start);
        if groups.len() <= 64 + 1 {
            let bits = self.words[self.offsets[2]] & candidates;
            let child = Self::extreme(bits, backward);
            let pos = if bits != 0 { child } else { groups.len() - 1 };
            let value = groups[pos][backward as usize];
            return (value != usize::MAX).then_some(value);
        }
        index = group;
        let mut height = 2;
        loop {
            let bits = *self.words.get(self.offsets[height] + index / 64)? & candidates;
            index /= 64;
            if bits != 0 {
                index = index * 64 + Self::extreme(bits, backward);
                for &offset in self.offsets[2..height].iter().rev() {
                    index = index * 64 + Self::extreme(self.words[offset + index], backward);
                }
                return Some(groups[index][backward as usize]);
            }
            candidates = mask(index, !backward);
            height += 1;
        }
    }

    const BLOCK_BITS: usize = 64 * 64;

    fn init(bits: BitSet) -> Self {
        let len = bits.len();
        // The final offset marks the end of the highest level.
        let mut offsets = [0; usize::BITS.div_ceil(6) as usize + 1];
        let mut size = 0;
        let mut count = len.div_ceil(Self::BLOCK_BITS);
        for (level, offset) in offsets.iter_mut().enumerate() {
            *offset = size;
            size += count;
            count = if count == 1 && level >= 2 {
                0
            } else {
                count.div_ceil(64)
            };
        }
        // The last pair represents a search that ran out of groups in either direction.
        let mut groups = vec![[usize::MAX, 0]; len.div_ceil(64 * Self::BLOCK_BITS) + 1];
        *groups.last_mut().unwrap() = [usize::MAX; 2];
        Self {
            bits,
            words: vec![0; size],
            offsets,
            extrema: [
                vec![[usize::MAX, 0]; len.div_ceil(Self::BLOCK_BITS)],
                groups,
            ],
        }
    }

    // Each affected child changed between empty and nonempty.
    fn propagate(&mut self, mut child: usize) {
        for &offset in &self.offsets {
            if offset == self.words.len() {
                break;
            }
            let word = &mut self.words[offset + child / 64];
            let was_empty = *word == 0;
            let shift = child % 64;
            *word ^= 1 << shift;
            if was_empty == (*word == 0) {
                break;
            }
            child /= 64;
        }
    }

    #[inline]
    fn refresh(&mut self, level: usize, block: usize) {
        let bits = self.words[self.offsets[level] + block];
        self.extrema[level][block] = if bits == 0 {
            [usize::MAX, 0]
        } else {
            let first = block * 64 + Self::extreme(bits, false);
            let last = block * 64 + Self::extreme(bits, true);
            if level == 0 {
                [
                    first * 64 + Self::extreme(self.bits.words()[first], false),
                    last * 64 + Self::extreme(self.bits.words()[last], true),
                ]
            } else {
                [self.extrema[0][first][0], self.extrema[0][last][1]]
            }
        };
    }

    #[inline]
    fn extreme(bits: u64, backward: bool) -> usize {
        if backward {
            63usize.wrapping_sub(bits.leading_zeros() as usize)
        } else {
            bits.trailing_zeros() as usize
        }
    }
}

impl From<BitSet> for DaryBitSet {
    fn from(bits: BitSet) -> Self {
        let mut set = Self::init(bits);
        let summarize = |lower: &[u64], upper: &mut [u64]| {
            for (word, chunk) in upper.iter_mut().zip(lower.chunks(64)) {
                for (i, &child) in chunk.iter().enumerate() {
                    *word |= u64::from(child != 0) << i;
                }
            }
        };
        summarize(set.bits.words(), &mut set.words);
        for level in set.offsets.windows(2) {
            let (lower, upper) = set.words.split_at_mut(level[1]);
            summarize(&lower[level[0]..], upper);
        }
        for level in 0..2 {
            for block in 0..set.offsets[level + 1] - set.offsets[level] {
                set.refresh(level, block);
            }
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
        let boundary = 64usize.pow(4);
        let mut set = DaryBitSet::new(boundary + 8192);
        for gap in [4096, 64] {
            set.set(boundary - gap, true);
            set.set(boundary + gap, true);
        }
        for gap in [64, 4096] {
            assert_eq!(set.next_one(boundary - 1), Some(boundary + gap));
            assert_eq!(set.prev_one(boundary + 1), Some(boundary - gap));
            set.set(boundary - gap, false);
            set.set(boundary + gap, false);
        }
    }
}
