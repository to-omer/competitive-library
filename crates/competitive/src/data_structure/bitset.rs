use super::RangeBoundsExt;
use std::{
    cmp::Ordering,
    mem::MaybeUninit,
    ops::{
        BitAnd, BitAndAssign, BitOr, BitOrAssign, BitXor, BitXorAssign, Not, Range, RangeBounds,
        Shl, ShlAssign, Shr, ShrAssign,
    },
};

const BIT_AND: u8 = 0;
const BIT_OR: u8 = 1;
const BIT_XOR: u8 = 2;

#[repr(C, align(64))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct Block([u64; 8]);

/// Packed bits for bulk operations. Use `DaryBitSet` for frequent predecessor
/// and successor queries, which can scan all words here. Use `RankSelectBitSet`
/// for repeated rank and range count queries at a fixed length.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BitSet {
    size: usize,
    bits: Vec<Block>,
}

impl BitSet {
    pub fn new(size: usize) -> Self {
        Self {
            size,
            bits: vec![Block::default(); size.div_ceil(512)],
        }
    }

    pub fn len(&self) -> usize {
        self.size
    }

    pub fn is_empty(&self) -> bool {
        self.size == 0
    }

    /// Parses ASCII `0` and `1`, with the first character at bit index zero.
    /// Returns `None` if any other character occurs.
    pub fn from_binary(s: &str) -> Option<Self> {
        let bytes = s.as_bytes();
        let mut bits = Self::new(bytes.len());
        let end = bytes.len() / 64 * 64;
        #[cfg(target_arch = "x86_64")]
        let parsed = if is_x86_feature_detected!("avx512f") && is_x86_feature_detected!("avx512bw")
        {
            // SAFETY: AVX-512F and AVX-512BW are available; each complete chunk contains 64 bytes.
            unsafe { simd::parse_binary_avx512(&bytes[..end], bits.words_mut()) }
        } else if is_x86_feature_detected!("avx2") {
            // SAFETY: AVX2 is available; each complete chunk contains 64 bytes.
            unsafe { simd::parse_binary_avx2(&bytes[..end], bits.words_mut()) }
        } else {
            Self::parse_binary_scalar(&bytes[..end], bits.words_mut())
        };
        #[cfg(not(target_arch = "x86_64"))]
        let parsed = Self::parse_binary_scalar(&bytes[..end], bits.words_mut());
        if !parsed || !Self::parse_binary_scalar(&bytes[end..], &mut bits.words_mut()[end / 64..]) {
            return None;
        }
        Some(bits)
    }

    fn parse_binary_scalar(bytes: &[u8], words: &mut [u64]) -> bool {
        fn parse(chunk: &[u8], word: &mut u64) -> bool {
            let (full, tail) = chunk.as_chunks();
            let mut value = 0;
            for (i, byte) in full.iter().enumerate() {
                let x = u64::from_le_bytes(*byte);
                if x & 0xfefe_fefe_fefe_fefe != 0x3030_3030_3030_3030 {
                    return false;
                }
                value |= ((x & 0x0101_0101_0101_0101).wrapping_mul(0x0102_0408_1020_4080) >> 56)
                    << (i * 8);
            }
            for (i, &b) in tail.iter().enumerate() {
                if b != b'0' && b != b'1' {
                    return false;
                }
                value |= u64::from(b & 1) << (full.len() * 8 + i);
            }
            *word = value;
            true
        }
        let (full, tail) = bytes.as_chunks::<64>();
        for (chunk, word) in full.iter().zip(&mut *words) {
            if !parse(chunk, word) {
                return false;
            }
        }
        tail.is_empty() || parse(tail, &mut words[full.len()])
    }

    pub fn ones(size: usize) -> Self {
        let mut self_ = Self {
            size,
            bits: vec![Block([u64::MAX; 8]); size.div_ceil(512)],
        };
        self_.trim();
        self_
    }

    pub fn get(&self, i: usize) -> bool {
        self.bits[i >> 9].0[i >> 6 & 7] & (1 << (i & 63)) != 0
    }

    pub fn set(&mut self, i: usize, b: bool) {
        let word = &mut self.bits[i >> 9].0[i >> 6 & 7];
        if b {
            *word |= 1 << (i & 63);
        } else {
            *word &= !(1 << (i & 63));
        }
    }

    /// Clears all bits.
    pub fn reset(&mut self) {
        self.bits.fill(Block::default());
    }

    /// Sets all bits to `value`.
    pub fn fill(&mut self, value: bool) {
        self.bits.fill(Block([if value { u64::MAX } else { 0 }; 8]));
        self.trim();
    }

    /// Tests whether any bit is set.
    #[inline]
    pub fn any(&self) -> bool {
        !self.none()
    }

    /// Tests whether all bits are unset.
    #[inline]
    pub fn none(&self) -> bool {
        #[cfg(target_arch = "x86_64")]
        if self.bits.len() >= 4 {
            if self.bits[0].0[0] != 0 {
                return false;
            }
            if is_x86_feature_detected!("avx512f") {
                // SAFETY: blocks are 64-byte aligned and feature detection checked AVX-512F.
                return unsafe { simd::test_avx512::<false>(&self.bits) };
            }
            if is_x86_feature_detected!("avx2") {
                // SAFETY: 64-byte alignment also satisfies AVX2 and feature detection checked it.
                return unsafe { simd::test_avx2::<false>(&self.bits) };
            }
        }
        self.bits.iter().all(|block| block.0 == [0; 8])
    }

    /// Tests whether all bits are set.
    #[inline(always)]
    pub fn all(&self) -> bool {
        let words = self.words();
        let full_words = self.size >> 6;
        #[cfg(target_arch = "x86_64")]
        if self.size >= 4 * 512 {
            let full_blocks = self.size >> 9;
            if words[0] != u64::MAX {
                return false;
            }
            let full_blocks_are_set = if is_x86_feature_detected!("avx512f") {
                // SAFETY: blocks are 64-byte aligned and feature detection checked AVX-512F.
                Some(unsafe { simd::test_avx512::<true>(&self.bits[..full_blocks]) })
            } else if is_x86_feature_detected!("avx2") {
                // SAFETY: 64-byte alignment also satisfies AVX2 and feature detection checked it.
                Some(unsafe { simd::test_avx2::<true>(&self.bits[..full_blocks]) })
            } else {
                None
            };
            if let Some(full_blocks_are_set) = full_blocks_are_set {
                return full_blocks_are_set
                    && words[full_blocks * 8..full_words]
                        .iter()
                        .all(|&word| word == u64::MAX)
                    && (self.size & 63 == 0
                        || words[full_words] == u64::MAX >> (64 - (self.size & 63)));
            }
        }
        if self.size & 63 == 0 {
            return words.iter().all(|&word| word == u64::MAX);
        }
        words[..full_words].iter().all(|&word| word == u64::MAX)
            && words[full_words] == u64::MAX >> (64 - (self.size & 63))
    }

    /// Iterates over set-bit indices in ascending order.
    pub fn iter_ones(&self) -> impl DoubleEndedIterator<Item = usize> + '_ {
        self.words()
            .iter()
            .copied()
            .enumerate()
            .flat_map(|(index, word)| WordOnes { index, word })
    }

    /// Iterates over set-bit indices in `range` in ascending order.
    pub fn iter_ones_range<R>(&self, range: R) -> impl DoubleEndedIterator<Item = usize> + '_
    where
        R: RangeBounds<usize>,
    {
        let range = self.range(range);
        let first = range.start >> 6;
        self.words()[first..range.end.div_ceil(64)]
            .iter()
            .copied()
            .enumerate()
            .flat_map(move |(offset, mut word)| {
                let index = first + offset;
                if index == first {
                    word &= u64::MAX << (range.start & 63);
                }
                if index == range.end >> 6 {
                    word &= !(u64::MAX << (range.end & 63));
                }
                WordOnes { index, word }
            })
    }

    /// Counts set bits.
    #[inline]
    pub fn count_ones(&self) -> u64 {
        let words = self.words();
        #[cfg(target_arch = "x86_64")]
        if words.len() >= 4 {
            if is_x86_feature_detected!("avx512f") && is_x86_feature_detected!("avx512vpopcntdq") {
                // SAFETY: blocks are aligned and feature detection checked both requirements.
                return unsafe { simd::count_ones_avx512(&self.bits) };
            }
            if is_x86_feature_detected!("avx2") {
                // SAFETY: 64-byte alignment also satisfies AVX2 and feature detection checked it.
                return unsafe { simd::count_ones_avx2(&self.bits) };
            }
        }
        count_words(words)
    }

    /// Counts unset bits.
    #[inline]
    pub fn count_zeros(&self) -> u64 {
        self.size as u64 - self.count_ones()
    }

    pub fn push(&mut self, b: bool) {
        if self.size & 511 == 0 {
            self.bits.push(Block::default());
        }
        if b {
            self.bits[self.size >> 9].0[self.size >> 6 & 7] |= 1 << (self.size & 63);
        }
        self.size += 1;
    }

    pub fn resize(&mut self, new_size: usize) {
        match self.size.cmp(&new_size) {
            Ordering::Less => self.bits.resize(new_size.div_ceil(512), Block::default()),
            Ordering::Equal => {}
            Ordering::Greater => self.bits.truncate(new_size.div_ceil(512)),
        }
        self.size = new_size;
        self.trim();
    }

    /// Assigns `self | (self << rhs)` to `self`.
    #[inline]
    pub fn shl_bitor_assign(&mut self, rhs: usize) {
        self.shift::<true, true>(rhs);
    }

    /// Assigns `self | (self >> rhs)` to `self`.
    #[inline]
    pub fn shr_bitor_assign(&mut self, rhs: usize) {
        self.shift::<false, true>(rhs);
    }

    /// Returns words in increasing bit-index order; unused high bits in the last word are zero.
    pub fn words(&self) -> &[u64] {
        // SAFETY: `Block` is exactly eight contiguous `u64`s, with no trailing padding.
        unsafe { std::slice::from_raw_parts(self.bits.as_ptr().cast(), self.size.div_ceil(64)) }
    }

    /// Returns mutable words in increasing bit-index order.
    /// Callers must keep unused high bits in the last word zero.
    pub fn words_mut(&mut self) -> &mut [u64] {
        let len = self.size.div_ceil(64);
        // SAFETY: `Block` is exactly eight contiguous `u64`s, with no trailing padding.
        unsafe { std::slice::from_raw_parts_mut(self.bits.as_mut_ptr().cast(), len) }
    }

    /// Counts set bits in `range`.
    #[inline]
    pub fn count_ones_range<R>(&self, range: R) -> u64
    where
        R: RangeBounds<usize>,
    {
        let Some([(first, left), (last, right)]) = word_masks(self.range(range)) else {
            return 0;
        };
        let words = self.words();
        if first == last {
            return (words[first] & left & right).count_ones() as u64;
        }
        let left = words[first] & left;
        let right = words[last] & right;
        let middle = &words[first + 1..last];
        #[cfg(target_arch = "x86_64")]
        if is_x86_feature_detected!("avx512f")
            && is_x86_feature_detected!("avx512vpopcntdq")
            && is_x86_feature_detected!("popcnt")
        {
            // SAFETY: AVX-512F, AVX-512VPOPCNTDQ and POPCNT are available.
            return unsafe { simd::count_range_avx512(middle, left, right) };
        }
        #[cfg(target_arch = "x86_64")]
        if is_x86_feature_detected!("avx2") && is_x86_feature_detected!("popcnt") {
            // SAFETY: AVX2 and POPCNT are available.
            return unsafe { simd::count_range_avx2(middle, left, right) };
        }
        count_range(middle, left, right)
    }

    /// Inverts the bits in `range`.
    pub fn flip_range<R>(&mut self, range: R)
    where
        R: RangeBounds<usize>,
    {
        let Some([(first, left), (last, right)]) = word_masks(self.range(range)) else {
            return;
        };
        let words = self.words_mut();
        if first == last {
            words[first] ^= left & right;
            return;
        }
        words[first] ^= left;
        words[last] ^= right;
        let middle = &mut words[first + 1..last];
        #[cfg(target_arch = "x86_64")]
        if is_x86_feature_detected!("avx2") {
            // SAFETY: AVX2 is available.
            unsafe { simd::flip_range_avx2(middle) };
            return;
        }
        flip_words(middle);
    }

    /// Sets all bits in `range` to `value`.
    pub fn fill_range<R>(&mut self, range: R, value: bool)
    where
        R: RangeBounds<usize>,
    {
        let Some([(first, left), (last, right)]) = word_masks(self.range(range)) else {
            return;
        };
        let words = self.words_mut();
        let fill = if value { u64::MAX } else { 0 };
        let assign = |word: &mut u64, mask: u64| *word = (*word & !mask) | (fill & mask);
        if first == last {
            assign(&mut words[first], left & right);
            return;
        }
        assign(&mut words[first], left);
        assign(&mut words[last], right);
        let middle = &mut words[first + 1..last];
        #[cfg(target_arch = "x86_64")]
        if use_avx512_for_updates() {
            // SAFETY: AVX-512F is available.
            unsafe { simd::fill_range_avx512(middle, fill) };
            return;
        }
        #[cfg(target_arch = "x86_64")]
        if is_x86_feature_detected!("avx2") {
            // SAFETY: AVX2 is available.
            unsafe { simd::fill_range_avx2(middle, fill) };
            return;
        }
        middle.fill(fill);
    }

    /// Returns the longest run of `value` in `range`, or zero for an empty range.
    pub fn longest_run<R>(&self, range: R, value: bool) -> usize
    where
        R: RangeBounds<usize>,
    {
        let Some([(first, left), (last, right)]) = word_masks(self.range(range)) else {
            return 0;
        };
        let words = self.words();
        let invert = if value { 0 } else { u64::MAX };
        let mut best = 0;
        let mut suffix = 0;
        let mut scan = |word: u64| {
            if word == u64::MAX {
                suffix += 64;
                return;
            }
            best = best.max(suffix + word.trailing_ones() as usize);
            suffix = word.leading_ones() as usize;
            // Runs touching an edge are counted across words. Interior runs have at most 62 bits.
            if best >= 62 || word == 0 {
                return;
            }
            let mut starts = word;
            let mut len = 0;
            // Each remaining bit starts a run of at least len + 1 bits.
            for step in [1, 2, 4, 8, 16] {
                let next = starts & (starts >> step);
                if next == 0 {
                    if best >= 2 * step - 1 {
                        return;
                    }
                    break;
                }
                starts = next;
                len += step;
            }
            if best > len {
                starts &= starts >> (best - len);
                len = best;
            }
            while starts != 0 {
                starts &= starts >> 1;
                len += 1;
            }
            best = len;
        };
        if first == last {
            scan((words[first] ^ invert) & left & right);
        } else {
            scan((words[first] ^ invert) & left);
            for &word in &words[first + 1..last] {
                scan(word ^ invert);
            }
            scan((words[last] ^ invert) & right);
        }
        best.max(suffix)
    }

    /// Copies `range` into a new bitset, starting at index zero.
    pub fn slice<R>(&self, range: R) -> Self
    where
        R: RangeBounds<usize>,
    {
        let range = self.range(range);
        let mut result = Self::new(range.len());
        result.bitop_from(self, range, 0, |_, src| src);
        result
    }

    /// Reverses the order of the bits in place.
    pub fn reverse(&mut self) {
        let padding = self.size.wrapping_neg() % 64;
        let words = self.words_mut();
        #[cfg(target_arch = "x86_64")]
        if words.len() >= 8 && is_x86_feature_detected!("avx2") {
            if is_x86_feature_detected!("avx512f") && is_x86_feature_detected!("avx512bw") {
                // SAFETY: AVX-512F and AVX-512BW are available.
                unsafe { simd::reverse_avx512(words) };
                if padding != 0 && is_x86_feature_detected!("avx512vbmi2") {
                    // SAFETY: AVX-512F and AVX-512VBMI2 are available and the first block exists.
                    unsafe { simd::shift_avx512::<false, false>(&mut self.bits, padding) };
                    return;
                }
            } else {
                // SAFETY: AVX2 is available.
                unsafe { simd::reverse_avx2(words) };
            }
            if padding != 0 {
                // SAFETY: AVX2 is available and padding is less than one word.
                unsafe { simd::shift_avx2::<false, false>(words, padding) };
            }
            return;
        }
        reverse_words(words);
        if padding != 0 {
            shift_words::<false, false>(words, padding);
        }
    }

    /// Moves the first `mid` bits to the end, in increasing index order.
    pub fn rotate_left(&mut self, mid: usize) {
        assert!(mid <= self.size);
        let (whole, shift) = (mid / 64, mid % 64);
        let size = self.size;
        let words = self.words_mut();
        words.rotate_left(whole);
        // The old final word now precedes the moved prefix. Close its padding gap.
        if !size.is_multiple_of(64) {
            let tail = &mut words[size / 64 - whole..];
            let padding = 64 - size % 64;
            tail[0] <<= padding;
            shift_slice::<false, false>(tail, padding);
        }
        if shift != 0 {
            let wrap = words[0] & ((1 << shift) - 1);
            *self >>= shift;
            let end = size - shift;
            let tail = &mut self.words_mut()[end / 64..];
            tail[0] |= wrap << (end % 64);
            if tail.len() == 2 {
                tail[1] |= wrap >> (64 - end % 64);
            }
        }
    }

    /// Moves the last `k` bits to the front.
    pub fn rotate_right(&mut self, k: usize) {
        self.rotate_left(self.size - k);
    }

    /// Applies a bitwise `op(dst, src)` to the bits starting at `dest` and
    /// `other[src]`. Use `|_, x| x` to copy. Each output bit must depend only
    /// on the corresponding input bits.
    pub fn bitop_from<R, F>(&mut self, other: &Self, src: R, dest: usize, op: F)
    where
        R: RangeBounds<usize>,
        F: Fn(u64, u64) -> u64,
    {
        self.bitop_range(Some(other.words()), other.range(src), dest, op);
    }

    /// Like `bitop_from`, reading the original bits of `self[src]` even on overlap.
    /// For OR with a shift of the whole bitset, use `shl_bitor_assign` or
    /// `shr_bitor_assign`, which also accept shifts beyond the bit length.
    pub fn bitop_within<R, F>(&mut self, src: R, dest: usize, op: F)
    where
        R: RangeBounds<usize>,
        F: Fn(u64, u64) -> u64,
    {
        self.bitop_range(None, self.range(src), dest, op);
    }

    fn trim(&mut self) {
        let used_words = self.size.div_ceil(64) & 7;
        if let Some(last) = self.bits.last_mut() {
            if self.size & 63 != 0 {
                last.0[(self.size >> 6) & 7] &= u64::MAX >> (64 - (self.size & 63));
            }
            if used_words != 0 {
                last.0[used_words..].fill(0);
            }
        }
    }

    #[inline]
    fn bitop_assign<const OP: u8>(&mut self, rhs: &Self) {
        assert_eq!(
            self.size, rhs.size,
            "bitwise operations require equal lengths"
        );
        #[cfg(target_arch = "x86_64")]
        if self.size.div_ceil(64) >= 8 && is_x86_feature_detected!("avx2") {
            // SAFETY: AVX2 is available.
            unsafe { simd::bitop_avx2::<OP>(self.words_mut(), rhs.words()) };
            return;
        }
        bitop::<OP>(self.words_mut(), rhs.words());
    }

    #[inline]
    fn shift<const LEFT: bool, const OR_ASSIGN: bool>(&mut self, rhs: usize) {
        if rhs == 0 {
            return;
        }
        if rhs >= self.size {
            if !OR_ASSIGN {
                self.reset();
            }
            return;
        }
        #[cfg(target_arch = "x86_64")]
        if self.size.div_ceil(64) - rhs / 64 >= 8
            && is_x86_feature_detected!("avx512f")
            && is_x86_feature_detected!("avx512vbmi2")
        {
            // SAFETY: both CPU features are available and rhs is within the bit length.
            unsafe { simd::shift_avx512::<LEFT, OR_ASSIGN>(&mut self.bits, rhs) };
            if LEFT && !self.size.is_multiple_of(512) {
                self.trim();
            }
            return;
        }
        shift_slice::<LEFT, OR_ASSIGN>(self.words_mut(), rhs);
        if LEFT && self.size & 63 != 0 {
            self.trim();
        }
    }

    fn range<R>(&self, range: R) -> Range<usize>
    where
        R: RangeBounds<usize>,
    {
        let range = range.to_range_bounded(0, self.size).expect("invalid range");
        range.start.min(range.end)..range.end
    }

    fn bitop_range<F>(&mut self, other: Option<&[u64]>, src: Range<usize>, dest: usize, op: F)
    where
        F: Fn(u64, u64) -> u64,
    {
        assert!(dest <= self.size && src.len() <= self.size - dest);
        let words = self.words_mut();
        let Some([(first, left), (last, right)]) = word_masks(dest..dest + src.len()) else {
            return;
        };
        let edge = |i: usize, mask: u64| {
            let start = (i * 64).max(dest);
            let from = src.start + (start - dest);
            let source = other.unwrap_or(words);
            let (j, shift) = (from / 64, from % 64);
            let mut x = source[j] >> shift;
            if shift != 0 && j + 1 < source.len() {
                x |= source[j + 1] << (64 - shift);
            }
            let old = words[i];
            (old & !mask) | (op(old, x << (start % 64)) & mask)
        };
        // Save the edges before any overlapping writes. Interior words always
        // have two source words available, even when the shift is zero.
        if first == last {
            words[first] = edge(first, left & right);
            return;
        }
        let head = (!dest.is_multiple_of(64)).then(|| edge(first, left));
        let tail = edge(last, right);
        let from = src.start + dest.wrapping_neg() % 64;
        let middle = dest.div_ceil(64)..last;
        #[cfg(target_arch = "x86_64")]
        if use_avx512_for_updates() {
            // SAFETY: AVX-512F is available.
            unsafe { simd::bitop_range_avx512(words, other, from, middle, op) };
        } else if is_x86_feature_detected!("avx2") {
            // SAFETY: AVX2 is available.
            unsafe { simd::bitop_range_avx2(words, other, from, middle, op) };
        } else {
            bitop_words(words, other, from, middle, op);
        }
        #[cfg(not(target_arch = "x86_64"))]
        bitop_words(words, other, from, middle, op);
        if let Some(head) = head {
            words[first] = head;
        }
        words[last] = tail;
    }
}

impl Extend<bool> for BitSet {
    fn extend<T: IntoIterator<Item = bool>>(&mut self, iter: T) {
        for bit in iter {
            self.push(bit);
        }
    }
}

impl FromIterator<bool> for BitSet {
    fn from_iter<T: IntoIterator<Item = bool>>(iter: T) -> Self {
        let mut set = BitSet::new(0);
        set.extend(iter);
        set
    }
}

/// Formats bits in increasing index order as a string accepted by `BitSet::from_binary`.
impl std::fmt::Display for BitSet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        const TABLE: [[u8; 8]; 256] = {
            let mut table = [[b'0'; 8]; 256];
            let mut i = 0;
            while i < 256 {
                let mut j = 0;
                while j < 8 {
                    table[i][j] |= ((i >> j) & 1) as u8;
                    j += 1;
                }
                i += 1;
            }
            table
        };

        fn write_scalar(bytes: &mut [MaybeUninit<u8>], words: &[u64]) {
            for (chunk, &word) in bytes.as_chunks_mut::<64>().0.iter_mut().zip(words) {
                for (out, byte) in chunk.as_chunks_mut().0.iter_mut().zip(word.to_le_bytes()) {
                    *out = TABLE[byte as usize].map(MaybeUninit::new);
                }
            }
        }

        let write: unsafe fn(&mut [MaybeUninit<u8>], &[u64]) = write_scalar;
        #[cfg(target_arch = "x86_64")]
        let write = if is_x86_feature_detected!("avx512f") && is_x86_feature_detected!("avx512bw") {
            simd::write_binary_avx512
        } else if is_x86_feature_detected!("avx2") {
            simd::write_binary_avx2
        } else {
            write
        };
        let mut remaining = self.size;
        let mut bytes = [MaybeUninit::uninit(); 4096];
        for words in self.words().chunks(bytes.len() / 64) {
            let output = &mut bytes[..words.len() * 64];
            let len = remaining.min(output.len());
            // SAFETY: the selected features are available. Each word initializes
            // 64 bytes of ASCII digits, including any padding in the last word.
            let digits = unsafe {
                write(output, words);
                let data = std::slice::from_raw_parts(output.as_ptr().cast(), len);
                std::str::from_utf8_unchecked(data)
            };
            f.write_str(digits)?;
            remaining -= len;
        }
        Ok(())
    }
}

impl ShlAssign<usize> for BitSet {
    #[inline]
    fn shl_assign(&mut self, rhs: usize) {
        self.shift::<true, false>(rhs);
    }
}

impl Shl<usize> for BitSet {
    type Output = Self;
    fn shl(mut self, rhs: usize) -> Self::Output {
        self <<= rhs;
        self
    }
}

impl ShrAssign<usize> for BitSet {
    #[inline]
    fn shr_assign(&mut self, rhs: usize) {
        self.shift::<false, false>(rhs);
    }
}

impl Shr<usize> for BitSet {
    type Output = Self;
    fn shr(mut self, rhs: usize) -> Self::Output {
        self >>= rhs;
        self
    }
}

impl BitOrAssign<&BitSet> for BitSet {
    #[inline]
    fn bitor_assign(&mut self, rhs: &Self) {
        self.bitop_assign::<BIT_OR>(rhs);
    }
}

impl BitOr<&BitSet> for BitSet {
    type Output = Self;
    fn bitor(mut self, rhs: &Self) -> Self::Output {
        self |= rhs;
        self
    }
}

impl BitOr<&BitSet> for &BitSet {
    type Output = BitSet;
    fn bitor(self, rhs: &BitSet) -> Self::Output {
        let mut res = self.clone();
        res |= rhs;
        res
    }
}

impl BitAndAssign<&BitSet> for BitSet {
    #[inline]
    fn bitand_assign(&mut self, rhs: &Self) {
        self.bitop_assign::<BIT_AND>(rhs);
    }
}

impl BitAnd<&BitSet> for BitSet {
    type Output = Self;
    fn bitand(mut self, rhs: &Self) -> Self::Output {
        self &= rhs;
        self
    }
}

impl BitAnd<&BitSet> for &BitSet {
    type Output = BitSet;
    fn bitand(self, rhs: &BitSet) -> Self::Output {
        let mut res = self.clone();
        res &= rhs;
        res
    }
}

impl BitXorAssign<&BitSet> for BitSet {
    #[inline]
    fn bitxor_assign(&mut self, rhs: &Self) {
        self.bitop_assign::<BIT_XOR>(rhs);
    }
}

impl BitXor<&BitSet> for BitSet {
    type Output = Self;
    fn bitxor(mut self, rhs: &Self) -> Self::Output {
        self ^= rhs;
        self
    }
}

impl BitXor<&BitSet> for &BitSet {
    type Output = BitSet;
    fn bitxor(self, rhs: &BitSet) -> Self::Output {
        let mut res = self.clone();
        res ^= rhs;
        res
    }
}

impl Not for BitSet {
    type Output = Self;
    fn not(mut self) -> Self::Output {
        flip_words(self.words_mut());
        self.trim();
        self
    }
}

impl Not for &BitSet {
    type Output = BitSet;
    fn not(self) -> Self::Output {
        !self.clone()
    }
}

#[inline(always)]
fn bitop<const OP: u8>(lhs: &mut [u64], rhs: &[u64]) {
    for (lhs, &rhs) in lhs.iter_mut().zip(rhs) {
        *lhs = match OP {
            BIT_AND => *lhs & rhs,
            BIT_OR => *lhs | rhs,
            BIT_XOR => *lhs ^ rhs,
            _ => unreachable!(),
        };
    }
}

#[inline(always)]
fn shift_words<const LEFT: bool, const OR_ASSIGN: bool>(bits: &mut [u64], rhs: usize) {
    let word_shift = rhs / 64;
    let bit_shift = rhs % 64;
    let len = bits.len();
    let remaining = len - word_shift;
    let first = usize::from(bit_shift != 0);
    for offset in (first..remaining).rev() {
        let source = if LEFT { offset } else { len - 1 - offset };
        let target = if LEFT {
            source + word_shift
        } else {
            source - word_shift
        };
        let value = if bit_shift == 0 {
            bits[source]
        } else if LEFT {
            (bits[source] << bit_shift) | (bits[source - 1] >> (64 - bit_shift))
        } else {
            (bits[source] >> bit_shift) | (bits[source + 1] << (64 - bit_shift))
        };
        bits[target] = if OR_ASSIGN {
            bits[target] | value
        } else {
            value
        };
    }
    if bit_shift != 0 {
        let (target, value) = if LEFT {
            (word_shift, bits[0] << bit_shift)
        } else {
            (remaining - 1, bits[len - 1] >> bit_shift)
        };
        bits[target] = if OR_ASSIGN {
            bits[target] | value
        } else {
            value
        };
    }
    if !OR_ASSIGN {
        if LEFT {
            bits[..word_shift].fill(0);
        } else {
            bits[remaining..].fill(0);
        }
    }
}

struct WordOnes {
    index: usize,
    word: u64,
}

impl Iterator for WordOnes {
    type Item = usize;

    fn next(&mut self) -> Option<usize> {
        if self.word == 0 {
            return None;
        }
        let bit = self.word.trailing_zeros() as usize;
        self.word &= self.word - 1;
        Some((self.index << 6) | bit)
    }
}

impl DoubleEndedIterator for WordOnes {
    fn next_back(&mut self) -> Option<usize> {
        if self.word == 0 {
            return None;
        }
        let bit = 63 - self.word.leading_zeros() as usize;
        self.word ^= 1 << bit;
        Some((self.index << 6) | bit)
    }
}

fn word_masks(range: Range<usize>) -> Option<[(usize, u64); 2]> {
    if range.is_empty() {
        return None;
    }
    let left = u64::MAX << (range.start % 64);
    let right = u64::MAX >> (range.end.wrapping_neg() % 64);
    Some([(range.start / 64, left), ((range.end - 1) / 64, right)])
}

#[inline(always)]
fn count_words(words: &[u64]) -> u64 {
    words.iter().map(|word| word.count_ones() as u64).sum()
}

#[inline(always)]
fn count_range(words: &[u64], left: u64, right: u64) -> u64 {
    (left.count_ones() + right.count_ones()) as u64 + count_words(words)
}

#[inline(always)]
fn flip_words(words: &mut [u64]) {
    for word in words {
        *word = !*word;
    }
}

#[inline(always)]
fn reverse_words(words: &mut [u64]) {
    words.reverse();
    for word in words {
        *word = word.reverse_bits();
    }
}

#[inline(always)]
fn bitop_words<F>(words: &mut [u64], other: Option<&[u64]>, from: usize, dest: Range<usize>, op: F)
where
    F: Fn(u64, u64) -> u64,
{
    let (base, shift) = (from / 64, from % 64);
    let left = shift.wrapping_neg() % 64;
    let high_mask = if shift == 0 { 0 } else { u64::MAX };
    let backward = other.is_none() && dest.start > base;
    let n = dest.len();
    assert!(dest.end <= words.len() && base + n < other.unwrap_or(words).len());
    let dst = words.as_mut_ptr();
    let src = other.map_or(dst.cast_const(), |s| s.as_ptr());
    for block in 0..n / 8 {
        let i = if backward {
            n - 8 * (block + 1)
        } else {
            8 * block
        };
        // SAFETY: i + 8 <= n, and the last source word at base + n is available.
        let source: [u64; 9] = unsafe { *src.add(base + i).cast() };
        // SAFETY: these eight words lie in dest. All overlapping reads are complete.
        let target: &mut [u64; 8] = unsafe { &mut *dst.add(dest.start + i).cast() };
        *target = std::array::from_fn(|j| {
            let high = (source[j + 1] & high_mask) << left;
            op(target[j], (source[j] >> shift) | high)
        });
    }
    for offset in 0..n % 8 {
        let i = if backward {
            n % 8 - 1 - offset
        } else {
            n / 8 * 8 + offset
        };
        let source = other.unwrap_or(words);
        let high = (source[base + i + 1] & high_mask) << left;
        let value = (source[base + i] >> shift) | high;
        let x = &mut words[dest.start + i];
        *x = op(*x, value);
    }
}

#[inline]
fn shift_slice<const LEFT: bool, const OR_ASSIGN: bool>(words: &mut [u64], rhs: usize) {
    #[cfg(target_arch = "x86_64")]
    if words.len() - rhs / 64 >= 8 && is_x86_feature_detected!("avx2") {
        // SAFETY: AVX2 is available and the word offset is below the length.
        unsafe { simd::shift_avx2::<LEFT, OR_ASSIGN>(words, rhs) };
        return;
    }
    shift_words::<LEFT, OR_ASSIGN>(words, rhs);
}

#[cfg(target_arch = "x86_64")]
fn use_avx512_for_updates() -> bool {
    // Keep short range updates inline when the build targets AVX2 but not AVX-512.
    (!cfg!(target_feature = "avx2") || cfg!(target_feature = "avx512f"))
        && is_x86_feature_detected!("avx512f")
}

#[cfg(target_arch = "x86_64")]
mod simd {
    use super::{
        Block, MaybeUninit, Range, bitop, bitop_words, count_range, count_words, flip_words,
        reverse_words, shift_words,
    };
    use std::arch::x86_64::*;

    #[target_feature(enable = "avx512f,avx512bw")]
    pub fn write_binary_avx512(bytes: &mut [MaybeUninit<u8>], words: &[u64]) {
        let one = _mm512_set1_epi8(1);
        let zero = _mm512_set1_epi8(b'0' as i8);
        for (chunk, &word) in bytes.as_chunks_mut::<64>().0.iter_mut().zip(words) {
            let value = _mm512_mask_add_epi8(zero, word, zero, one);
            // SAFETY: chunk has space for one 64-byte unaligned store.
            unsafe { _mm512_storeu_si512(chunk.as_mut_ptr().cast(), value) };
        }
    }

    #[target_feature(enable = "avx2")]
    pub fn write_binary_avx2(bytes: &mut [MaybeUninit<u8>], words: &[u64]) {
        let indices = _mm256_setr_epi64x(
            0,
            0x0101_0101_0101_0101,
            0x0202_0202_0202_0202,
            0x0303_0303_0303_0303,
        );
        let high = _mm256_add_epi8(indices, _mm256_set1_epi8(4));
        let mask = _mm256_set1_epi64x(0x8040_2010_0804_0201u64 as i64);
        let one = _mm256_set1_epi8(b'1' as i8);
        let zero = _mm256_setzero_si256();
        for (chunk, &word) in bytes.as_chunks_mut::<64>().0.iter_mut().zip(words) {
            let value = _mm256_set1_epi64x(word as i64);
            let lo = _mm256_shuffle_epi8(value, indices);
            let hi = _mm256_shuffle_epi8(value, high);
            let lo = _mm256_add_epi8(one, _mm256_cmpeq_epi8(_mm256_and_si256(lo, mask), zero));
            let hi = _mm256_add_epi8(one, _mm256_cmpeq_epi8(_mm256_and_si256(hi, mask), zero));
            // SAFETY: each of the two unaligned stores writes half of the 64-byte chunk.
            unsafe {
                _mm256_storeu_si256(chunk.as_mut_ptr().cast(), lo);
                _mm256_storeu_si256(chunk.as_mut_ptr().add(32).cast(), hi);
            }
        }
    }

    macro_rules! parse_binary {
        ($name:ident, $features:literal, $width:literal, $mask:ty,
         $set:ident, $load:ident, $and:ident, $or:ident, $xor:ident, $cmp:expr) => {
            #[target_feature(enable = $features)]
            pub fn $name(bytes: &[u8], words: &mut [u64]) -> bool {
                let one = $set(b'1' as i8);
                let zero = $set(b'0' as i8);
                let mut diff = $set(0);
                for (chunk, word) in bytes.as_chunks::<64>().0.iter().zip(words) {
                    let mut bits = 0;
                    for (i, bytes) in chunk.as_chunks::<$width>().0.iter().enumerate() {
                        // SAFETY: each array contains exactly one unaligned vector.
                        let value = unsafe { $load(bytes.as_ptr().cast()) };
                        diff = $or(diff, $xor(value, zero));
                        bits |= (($cmp)(value, one) as u64) << (i * $width);
                    }
                    *word = bits;
                }
                // Only the low bit may differ from ASCII '0' in any byte.
                ($cmp)($and(diff, $set(!1)), $set(0)) == <$mask>::MAX
            }
        };
    }

    parse_binary!(
        parse_binary_avx2,
        "avx2",
        32,
        u32,
        _mm256_set1_epi8,
        _mm256_loadu_si256,
        _mm256_and_si256,
        _mm256_or_si256,
        _mm256_xor_si256,
        |a, b| _mm256_movemask_epi8(_mm256_cmpeq_epi8(a, b)) as u32
    );
    parse_binary!(
        parse_binary_avx512,
        "avx512f,avx512bw",
        64,
        u64,
        _mm512_set1_epi8,
        _mm512_loadu_si512,
        _mm512_and_si512,
        _mm512_or_si512,
        _mm512_xor_si512,
        _mm512_cmpeq_epi8_mask
    );

    #[target_feature(enable = "avx2")]
    pub fn bitop_avx2<const OP: u8>(lhs: &mut [u64], rhs: &[u64]) {
        bitop::<OP>(lhs, rhs);
    }

    #[target_feature(enable = "avx2")]
    pub fn reverse_avx2(words: &mut [u64]) {
        reverse_words(words);
    }

    #[target_feature(enable = "avx512f,avx512bw")]
    pub fn reverse_avx512(words: &mut [u64]) {
        reverse_words(words);
    }

    #[target_feature(enable = "avx2")]
    pub fn flip_range_avx2(words: &mut [u64]) {
        flip_words(words);
    }

    #[target_feature(enable = "avx2")]
    pub fn fill_range_avx2(words: &mut [u64], fill: u64) {
        words.fill(fill);
    }

    #[target_feature(enable = "avx512f")]
    pub fn fill_range_avx512(words: &mut [u64], fill: u64) {
        words.fill(fill);
    }

    #[target_feature(enable = "avx2")]
    pub fn bitop_range_avx2<F>(
        words: &mut [u64],
        other: Option<&[u64]>,
        from: usize,
        dest: Range<usize>,
        op: F,
    ) where
        F: Fn(u64, u64) -> u64,
    {
        bitop_words(words, other, from, dest, op);
    }

    #[target_feature(enable = "avx512f")]
    pub fn bitop_range_avx512<F>(
        words: &mut [u64],
        other: Option<&[u64]>,
        from: usize,
        dest: Range<usize>,
        op: F,
    ) where
        F: Fn(u64, u64) -> u64,
    {
        bitop_words(words, other, from, dest, op);
    }

    #[target_feature(enable = "avx2")]
    #[inline]
    fn bit_popcount_avx2(value: __m256i) -> __m256i {
        let table = _mm256_set_epi64x(
            0x0403_0302_0302_0201,
            0x0302_0201_0201_0100,
            0x0403_0302_0302_0201,
            0x0302_0201_0201_0100,
        );
        let mask = _mm256_set1_epi8(15);
        let lo = _mm256_shuffle_epi8(table, _mm256_and_si256(value, mask));
        let hi = _mm256_shuffle_epi8(table, _mm256_and_si256(_mm256_srli_epi16::<4>(value), mask));
        _mm256_add_epi8(lo, hi)
    }

    #[target_feature(enable = "avx2")]
    #[inline]
    pub fn count_ones_avx2(bits: &[Block]) -> u64 {
        let zero = _mm256_setzero_si256();
        let mut sum = zero;
        let (batches, tail) = bits.as_chunks::<8>();
        let block_counts = |block: &Block| {
            let ptr = block.0.as_ptr().cast::<__m256i>();
            // SAFETY: a 64-byte aligned block contains two aligned 32-byte vectors.
            let (lo, hi) = unsafe { (_mm256_load_si256(ptr), _mm256_load_si256(ptr.add(1))) };
            _mm256_add_epi8(bit_popcount_avx2(lo), bit_popcount_avx2(hi))
        };
        for batch in batches {
            // Eight blocks contain at most 16 vectors with at most 8 set bits per byte.
            let mut counts = zero;
            for block in batch {
                counts = _mm256_add_epi8(counts, block_counts(block));
            }
            sum = _mm256_add_epi64(sum, _mm256_sad_epu8(counts, zero));
        }
        for block in tail {
            sum = _mm256_add_epi64(sum, _mm256_sad_epu8(block_counts(block), zero));
        }
        // SAFETY: the register and array have identical widths and every u64 bit pattern is valid.
        let lanes: [u64; 4] = unsafe { std::mem::transmute(sum) };
        lanes.into_iter().sum()
    }

    #[target_feature(enable = "avx512f,avx512vpopcntdq")]
    #[inline]
    pub fn count_ones_avx512(bits: &[Block]) -> u64 {
        let mut sum = _mm512_setzero_si512();
        for block in bits {
            // SAFETY: a Block stores one 64-byte vector and is aligned to 64 bytes.
            let value = unsafe { _mm512_load_si512(block.0.as_ptr().cast()) };
            sum = _mm512_add_epi64(sum, _mm512_popcnt_epi64(value));
        }
        // SAFETY: the register and array have identical widths and every u64 bit pattern is valid.
        let lanes: [u64; 8] = unsafe { std::mem::transmute(sum) };
        lanes.into_iter().sum()
    }

    #[target_feature(enable = "avx2,popcnt")]
    #[inline]
    pub fn count_range_avx2(words: &[u64], left: u64, right: u64) -> u64 {
        count_aligned(words, left, right, 120, |blocks| count_ones_avx2(blocks))
    }

    #[target_feature(enable = "avx512f,avx512vpopcntdq,popcnt")]
    pub fn count_range_avx512(words: &[u64], left: u64, right: u64) -> u64 {
        count_aligned(words, left, right, 512, |blocks| count_ones_avx512(blocks))
    }

    macro_rules! test_blocks {
        ($name:ident, $feature:literal, $lanes:literal,
         $load:ident, $set:ident, $xor:ident, $or:ident, $nonzero:expr) => {
            #[target_feature(enable = $feature)]
            pub fn $name<const ALL: bool>(bits: &[Block]) -> bool {
                let expected = $set(if ALL { -1 } else { 0 });
                let (batches, tail) = bits.as_chunks::<4>();
                for batch in batches {
                    let mut reduced = $set(0);
                    for block in batch {
                        for words in block.0.as_chunks::<$lanes>().0 {
                            // SAFETY: the block and vector-sized chunks have the required alignment.
                            let value = unsafe { $load(words.as_ptr().cast()) };
                            reduced = $or(reduced, $xor(value, expected));
                        }
                    }
                    if ($nonzero)(reduced) {
                        return false;
                    }
                }
                let expected = if ALL { u64::MAX } else { 0 };
                tail.iter()
                    .all(|block| block.0.iter().all(|&word| word == expected))
            }
        };
    }

    test_blocks!(
        test_avx2,
        "avx2",
        4,
        _mm256_load_si256,
        _mm256_set1_epi64x,
        _mm256_xor_si256,
        _mm256_or_si256,
        |value| _mm256_testz_si256(value, value) == 0
    );
    test_blocks!(
        test_avx512,
        "avx512f",
        8,
        _mm512_load_si512,
        _mm512_set1_epi64,
        _mm512_xor_si512,
        _mm512_or_si512,
        |value| _mm512_test_epi64_mask(value, value) != 0
    );

    #[target_feature(enable = "avx2")]
    /// # Safety
    /// The word offset (rhs / 64) must be less than the length of bits.
    pub unsafe fn shift_avx2<const LEFT: bool, const OR_ASSIGN: bool>(
        bits: &mut [u64],
        rhs: usize,
    ) {
        let word_shift = rhs / 64;
        let bit_shift = rhs % 64;
        let len = bits.len();
        let vectors = (len - word_shift - usize::from(bit_shift != 0)) / 4;
        let count = _mm_cvtsi64_si128(bit_shift as i64);
        let inverse = _mm_cvtsi64_si128((64 - bit_shift) as i64);
        let ptr = bits.as_mut_ptr();
        for i in 0..vectors {
            let target = if LEFT { len - (i + 1) * 4 } else { i * 4 };
            let source = if LEFT {
                target - word_shift
            } else {
                target + word_shift
            };
            // SAFETY: each vector fits in bits. For a nonzero bit shift the
            // range excludes the destination word with no adjacent source.
            unsafe {
                let mut value = _mm256_loadu_si256(ptr.add(source).cast());
                if bit_shift != 0 {
                    let carry = _mm256_loadu_si256(
                        ptr.add(if LEFT { source - 1 } else { source + 1 }).cast(),
                    );
                    value = if LEFT {
                        _mm256_or_si256(
                            _mm256_sll_epi64(value, count),
                            _mm256_srl_epi64(carry, inverse),
                        )
                    } else {
                        _mm256_or_si256(
                            _mm256_srl_epi64(value, count),
                            _mm256_sll_epi64(carry, inverse),
                        )
                    };
                }
                if OR_ASSIGN {
                    value = _mm256_or_si256(value, _mm256_loadu_si256(ptr.add(target).cast()));
                }
                _mm256_storeu_si256(ptr.add(target).cast(), value);
            }
        }
        let tail = if LEFT {
            &mut bits[..len - vectors * 4]
        } else {
            &mut bits[vectors * 4..]
        };
        shift_words::<LEFT, OR_ASSIGN>(tail, rhs);
    }

    #[target_feature(enable = "avx512f,avx512vbmi2")]
    /// # Safety
    /// The block offset (rhs / 512) must be less than the length of bits.
    pub unsafe fn shift_avx512<const LEFT: bool, const OR_ASSIGN: bool>(
        bits: &mut [Block],
        rhs: usize,
    ) {
        let block_shift = rhs / 512;
        let word_shift = rhs / 64 % 8;
        let bit_shift = rhs % 64;
        let len = bits.len();
        let remaining = len - block_shift;
        let words = _mm512_setr_epi64(0, 1, 2, 3, 4, 5, 6, 7);
        let offset = if LEFT { 8 - word_shift } else { word_shift };
        let current_indices = _mm512_add_epi64(words, _mm512_set1_epi64(offset as i64));
        let carry_indices = _mm512_add_epi64(
            current_indices,
            _mm512_set1_epi64(if LEFT { -1 } else { 1 }),
        );
        let count = _mm512_set1_epi64(bit_shift as i64);
        let ptr = bits.as_mut_ptr();
        for i in 0..remaining {
            let source = if LEFT {
                remaining - 1 - i
            } else {
                i + block_shift
            };
            let target = if LEFT { source + block_shift } else { i };
            // SAFETY: the source and destination are within the slices and blocks are aligned.
            unsafe {
                let current = _mm512_load_si512(ptr.add(source).cast());
                let mut value = current;
                if word_shift | bit_shift != 0 {
                    let adjacent = if LEFT && source > 0 {
                        _mm512_load_si512(ptr.add(source - 1).cast())
                    } else if !LEFT && source + 1 < len {
                        _mm512_load_si512(ptr.add(source + 1).cast())
                    } else {
                        _mm512_setzero_si512()
                    };
                    let (lo, hi) = if LEFT {
                        (adjacent, current)
                    } else {
                        (current, adjacent)
                    };
                    if word_shift != 0 {
                        value = _mm512_permutex2var_epi64(lo, current_indices, hi);
                    }
                    if bit_shift != 0 {
                        let carry = _mm512_permutex2var_epi64(lo, carry_indices, hi);
                        value = if LEFT {
                            _mm512_shldv_epi64(value, carry, count)
                        } else {
                            _mm512_shrdv_epi64(value, carry, count)
                        };
                    }
                }
                if OR_ASSIGN {
                    value = _mm512_or_si512(value, _mm512_load_si512(ptr.add(target).cast()));
                }
                _mm512_store_si512(ptr.add(target).cast(), value);
            }
        }
        if !OR_ASSIGN {
            if LEFT {
                bits[..block_shift].fill(Block::default());
            } else {
                bits[remaining..].fill(Block::default());
            }
        }
    }

    #[inline(always)]
    fn count_aligned<F>(words: &[u64], left: u64, right: u64, threshold: usize, count: F) -> u64
    where
        F: FnOnce(&[Block]) -> u64,
    {
        if words.len() < threshold {
            return count_range(words, left, right);
        }
        // SAFETY: a Block is eight consecutive u64s with no padding. align_to
        // selects the 64-byte aligned part and preserves the remaining words.
        let (head, blocks, tail) = unsafe { words.align_to() };
        count_range(head, left, right) + count_words(tail) + count(blocks)
    }
}

#[cfg(kani)]
mod verification {
    use super::*;

    #[kani::proof]
    #[kani::unwind(65)]
    fn proof_parse_binary_scalar() {
        let bytes: [u8; 64] = kani::any();
        let mut words = [0u64; 1];
        let parsed = BitSet::parse_binary_scalar(&bytes, &mut words);
        kani::assert(
            parsed == bytes.iter().all(|&byte| byte == b'0' || byte == b'1'),
            "For every 64-byte input, scalar binary parsing accepts exactly ASCII zeroes and ones",
        );
        if parsed {
            let index: usize = kani::any();
            kani::assume(index < 64);
            kani::assert(
                ((words[0] >> index) & 1 != 0) == (bytes[index] == b'1'),
                "For every valid 64-byte binary input and every bit index, scalar parsing stores that character at the corresponding bit in a zero-initialized word",
            );
        }
        kani::cover!(parsed && words[0] == u64::MAX);
        kani::cover!(parsed && words[0] == 1 << 63);
        kani::cover!(!parsed);
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn proof_shift_words() {
        let input: [u64; 3] = kani::any();
        let len: usize = kani::any();
        let shift: usize = kani::any();
        let index: usize = kani::any();
        kani::assume(len <= input.len() && index < len * 64 && shift <= len * 64);
        let bit = |words: &[u64], i: usize| (words[i / 64] >> (i % 64)) & 1;
        let left = if index >= shift {
            bit(&input, index - shift)
        } else {
            0
        };
        let right = if index + shift < len * 64 {
            bit(&input, index + shift)
        } else {
            0
        };
        let mut shifted = input;
        shift_words::<true, false>(&mut shifted[..len], shift);
        kani::assert(
            bit(&shifted, index) == left,
            "Left shift copies the source bit or inserts zero",
        );
        shifted = input;
        shift_words::<false, false>(&mut shifted[..len], shift);
        kani::assert(
            bit(&shifted, index) == right,
            "Right shift copies the source bit or inserts zero",
        );
        shifted = input;
        shift_words::<true, true>(&mut shifted[..len], shift);
        kani::assert(
            bit(&shifted, index) == bit(&input, index) | left,
            "Left shift and OR preserves existing and shifted set bits",
        );
        shifted = input;
        shift_words::<false, true>(&mut shifted[..len], shift);
        kani::assert(
            bit(&shifted, index) == bit(&input, index) | right,
            "Right shift and OR preserves existing and shifted set bits",
        );
        kani::cover!(shift == 65 && len == 3);
        kani::cover!(shift == len * 64);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::testutil::sample_usize;
    use crate::tools::{FastOutput, FastPrint, Xorshift};
    use std::{
        io::Write,
        mem::size_of,
        panic::{AssertUnwindSafe, catch_unwind},
    };

    fn check_binary_chunks(input: &[u8], valid: bool) {
        let end = input.len();
        let mut scalar = BitSet::new(end);
        assert_eq!(
            BitSet::parse_binary_scalar(input, scalar.words_mut()),
            valid
        );
        if valid {
            assert_model(
                &scalar,
                &input.iter().map(|&b| b == b'1').collect::<Vec<_>>(),
            );
        }
        #[cfg(target_arch = "x86_64")]
        {
            if is_x86_feature_detected!("avx2") {
                let mut parsed = BitSet::new(end);
                // SAFETY: AVX2 support was checked; input has full 64-byte chunks.
                assert_eq!(
                    unsafe { simd::parse_binary_avx2(input, parsed.words_mut()) },
                    valid
                );
                if valid {
                    assert_eq!(parsed, scalar);
                    let mut output = vec![MaybeUninit::uninit(); end];
                    // SAFETY: AVX2 support was checked; output has full 64-byte chunks.
                    unsafe { simd::write_binary_avx2(&mut output, parsed.words()) };
                    // SAFETY: the full-word store initializes every output byte.
                    let bytes =
                        unsafe { std::slice::from_raw_parts(output.as_ptr().cast::<u8>(), end) };
                    assert_eq!(bytes, input);
                }
            }
            if is_x86_feature_detected!("avx512f") && is_x86_feature_detected!("avx512bw") {
                let mut parsed = BitSet::new(end);
                // SAFETY: AVX-512BW support was checked; input has full 64-byte chunks.
                assert_eq!(
                    unsafe { simd::parse_binary_avx512(input, parsed.words_mut()) },
                    valid
                );
                if valid {
                    assert_eq!(parsed, scalar);
                    let mut output = vec![MaybeUninit::uninit(); end];
                    // SAFETY: AVX-512BW support was checked; output has full chunks.
                    unsafe { simd::write_binary_avx512(&mut output, parsed.words()) };
                    // SAFETY: the full-word store initializes every output byte.
                    let bytes =
                        unsafe { std::slice::from_raw_parts(output.as_ptr().cast::<u8>(), end) };
                    assert_eq!(bytes, input);
                }
            }
        }
    }

    #[test]
    fn test_binary_conversion() {
        let mut rng = Xorshift::new_with_seed(41513);
        let boundaries = [0, 1, 63, 64, 65, 1024, 4095, 4096, 4097];
        for case in 0..512 + boundaries.len() {
            let size = match case {
                512.. => boundaries[case - 512],
                _ if case % 3 == 0 => rng.random(0..32),
                _ if case % 3 == 1 => rng.random(0..512),
                _ => rng.random(0..20000),
            };
            let density = rng.rand(1010);
            let model: Vec<bool> = (0..size).map(|_| rng.rand(1009) < density).collect();
            let s: String = model.iter().map(|&b| if b { '1' } else { '0' }).collect();
            let expected: BitSet = model.iter().copied().collect();
            let parsed = BitSet::from_binary(&s).unwrap();
            assert_model(&parsed, &model);
            assert_eq!(parsed, expected);
            assert_eq!(expected.to_string(), s);
            let mut output = Vec::new();
            parsed.fast_print(&mut FastOutput::new(&mut output));
            assert_eq!(output, s.as_bytes());
            let words: Vec<u64> = model
                .chunks(64)
                .map(|chunk| {
                    chunk
                        .iter()
                        .enumerate()
                        .fold(0, |w, (i, &b)| w | (u64::from(b) << i))
                })
                .collect();
            assert_eq!(expected.words(), words);
            let mut packed = BitSet::new(size);
            packed.words_mut().copy_from_slice(&words);
            assert_model(&packed, &model);

            let mut unicode = s.clone();
            unicode.insert(
                rng.random(0..=size),
                char::from_u32(rng.random(0xe000..0x110000)).unwrap(),
            );
            assert!(BitSet::from_binary(&unicode).is_none());

            check_binary_chunks(&s.as_bytes()[..size / 64 * 64], true);
        }

        // Two full words and a tail containing both a full byte group and a partial one.
        let mut bytes: [u8; 143] = std::array::from_fn(|i| b'0' + (i & 1) as u8);
        for i in 0..bytes.len() {
            for bit in 1..8 {
                bytes[i] ^= 1 << bit;
                if bit < 7 {
                    assert!(BitSet::from_binary(std::str::from_utf8(&bytes).unwrap()).is_none());
                }
                if i < 128 {
                    check_binary_chunks(&bytes[..128], false);
                }
                bytes[i] ^= 1 << bit;
            }
        }
        // Equal errors in different vectors must not cancel.
        bytes[0] = b'2';
        bytes[64] = b'2';
        check_binary_chunks(&bytes[..128], false);

        assert!(write!(&mut [0; 8][..], "{}", BitSet::new(9)).is_err());
    }

    fn bitset(model: &[bool]) -> BitSet {
        let mut bits = BitSet::new(model.len());
        for (word, chunk) in bits.words_mut().iter_mut().zip(model.chunks(64)) {
            *word = chunk
                .iter()
                .rev()
                .fold(0, |word, &bit| word << 1 | bit as u64);
        }
        bits
    }

    fn assert_model(actual: &BitSet, expected: &[bool]) {
        assert_eq!(actual.len(), expected.len());
        assert_eq!(
            actual.iter_ones().collect::<Vec<_>>(),
            expected
                .iter()
                .enumerate()
                .filter_map(|(i, &bit)| bit.then_some(i))
                .collect::<Vec<_>>()
        );
        assert_eq!(
            actual.count_ones(),
            expected.iter().filter(|&&bit| bit).count() as u64
        );
        assert_eq!(
            actual.count_zeros(),
            expected.iter().filter(|&&bit| !bit).count() as u64
        );
        assert_eq!(actual.any(), expected.iter().any(|&bit| bit));
        assert_eq!(actual.none(), expected.iter().all(|&bit| !bit));
        assert_eq!(actual.all(), expected.iter().all(|&bit| bit));
        assert!(
            actual
                .bits
                .iter()
                .flat_map(|block| block.0)
                .skip(expected.len().div_ceil(64))
                .all(|word| word == 0)
        );
        if expected.len() & 63 != 0 {
            assert_eq!(actual.words().last().unwrap() >> (expected.len() & 63), 0);
        }
        for (i, &bit) in expected.iter().enumerate() {
            assert_eq!(actual.get(i), bit, "bit {i}");
        }
    }

    fn random_model(rng: &mut Xorshift, size: usize) -> Vec<bool> {
        (0..size)
            .map(|_| rng.random::<u64, _>(..) & 1 != 0)
            .collect()
    }

    fn bitset_sizes(rng: &mut Xorshift) -> Vec<usize> {
        let block_bits = size_of::<Block>() * u8::BITS as usize;
        let max_size = 16 * block_bits + 1;
        let mut sizes = sample_usize(rng, u64::BITS as usize, 0..=max_size, 30);
        // Cover dispatch at four and eight words, and the final word outside bitop_words.
        sizes.extend([3 * 64, 4 * 64, 5 * 64, 7 * 64, 10 * 64]);
        sizes.extend(
            (0..max_size)
                .step_by(block_bits)
                .flat_map(|boundary| boundary.saturating_sub(1)..=boundary + 1),
        );
        sizes.sort_unstable();
        sizes.dedup();
        sizes
    }

    #[test]
    fn access_fill_reset_push_extend_resize() {
        assert_eq!(size_of::<Block>(), 64);
        assert_eq!(std::mem::align_of::<Block>(), 64);
        let aligned = BitSet::new(1);
        assert_eq!(aligned.bits.as_ptr() as usize & 63, 0);

        let mut rng = Xorshift::default();
        for size in bitset_sizes(&mut rng) {
            let model = random_model(&mut rng, size);
            let mut actual: BitSet = model.iter().copied().collect();
            assert_model(&actual, &model);

            actual.fill(true);
            assert_model(&actual, &vec![true; size]);
            actual.fill(false);
            assert_model(&actual, &vec![false; size]);
            actual.fill(true);
            actual.reset();
            assert_model(&actual, &vec![false; size]);

            for (i, &value) in model.iter().enumerate() {
                actual.set(i, value);
            }
            assert_model(&actual, &model);

            let extra_len = rng.random(64..=128);
            let extra = random_model(&mut rng, extra_len);
            actual.extend(extra.iter().copied());
            let mut extended = model.clone();
            extended.extend(extra);
            assert_model(&actual, &extended);

            actual.resize(size / 2);
            assert_model(&actual, &model[..size / 2]);
            actual.resize(size + extra_len);
            let mut resized = model[..size / 2].to_vec();
            resized.resize(size + extra_len, false);
            assert_model(&actual, &resized);

            let value = rng.random::<u64, _>(..) & 1 != 0;
            actual.push(value);
            resized.push(value);
            assert_model(&actual, &resized);
        }
    }

    #[test]
    fn iter_ones_range_matches_boolean_model() {
        let mut rng = Xorshift::default();
        for size in bitset_sizes(&mut rng) {
            let model = random_model(&mut rng, size);
            let set = bitset(&model);
            let mut bounds = vec![rng.random(0..=size), rng.random(0..=size)];
            // Word boundaries at both ends select the partial-word masks.
            for edge in [0, 1, 63, 64, 65] {
                bounds.extend([edge.min(size), size.saturating_sub(edge)]);
            }
            bounds.push(size / 2);
            for &start in &bounds {
                for &end in &bounds {
                    let mut expected = (start..end).filter(|&i| model[i]);
                    let mut actual = set.iter_ones_range(start..end);
                    assert!(set.iter_ones_range(start..end).eq(expected.clone()));
                    assert_eq!(actual.next_back(), expected.next_back());
                    assert_eq!(actual.next(), expected.next());
                    assert!(actual.rev().eq(expected.rev()), "{size} {start}..{end}");
                }
            }
        }
    }

    #[test]
    fn bitwise_operations_match_boolean_model() {
        let mut rng = Xorshift::default();
        for size in bitset_sizes(&mut rng) {
            let lhs = random_model(&mut rng, size);
            let rhs = random_model(&mut rng, size);
            let lhs_set = bitset(&lhs);
            let rhs_set = bitset(&rhs);

            assert_model(
                &(&lhs_set & &rhs_set),
                &lhs.iter()
                    .zip(&rhs)
                    .map(|(&x, &y)| x & y)
                    .collect::<Vec<_>>(),
            );
            assert_model(
                &(&lhs_set | &rhs_set),
                &lhs.iter()
                    .zip(&rhs)
                    .map(|(&x, &y)| x | y)
                    .collect::<Vec<_>>(),
            );
            assert_model(
                &(&lhs_set ^ &rhs_set),
                &lhs.iter()
                    .zip(&rhs)
                    .map(|(&x, &y)| x ^ y)
                    .collect::<Vec<_>>(),
            );
            assert_model(&!&lhs_set, &lhs.iter().map(|&x| !x).collect::<Vec<_>>());
        }
    }

    #[test]
    fn shifts_match_boolean_model() {
        let mut rng = Xorshift::default();
        for size in bitset_sizes(&mut rng) {
            let model = random_model(&mut rng, size);
            let original = bitset(&model);
            for shift in sample_usize(&mut rng, 16, 0..=size + 512, 10)
                .into_iter()
                .chain([size, size + 1, usize::MAX])
            {
                let mut expected_left = vec![false; size];
                let mut expected_right = vec![false; size];
                for (i, &value) in model.iter().enumerate() {
                    if let Some(i) = i.checked_add(shift)
                        && i < size
                    {
                        expected_left[i] = value;
                    }
                    if i >= shift {
                        expected_right[i - shift] = value;
                    }
                }

                let mut actual = original.clone();
                actual <<= shift;
                assert_eq!(actual, bitset(&expected_left));
                let mut actual = original.clone();
                actual >>= shift;
                assert_eq!(actual, bitset(&expected_right));

                let mut expected = model.clone();
                for (value, shifted) in expected.iter_mut().zip(&expected_left) {
                    *value |= *shifted;
                }
                let mut actual = original.clone();
                actual.shl_bitor_assign(shift);
                assert_eq!(actual, bitset(&expected));

                let mut expected = model.clone();
                for (value, shifted) in expected.iter_mut().zip(&expected_right) {
                    *value |= *shifted;
                }
                let mut actual = original.clone();
                actual.shr_bitor_assign(shift);
                assert_eq!(actual, bitset(&expected));
            }
        }
    }

    #[test]
    fn bitwise_operations_reject_different_lengths_without_mutation() {
        let mut rng = Xorshift::default();
        for _ in 0..100 {
            let size = rng.random(0..=1024);
            let other_size = size + rng.random(1..=1024usize);
            let mut lhs = bitset(&random_model(&mut rng, size));
            let rhs = bitset(&random_model(&mut rng, other_size));
            let before = lhs.clone();
            let op = rng.random(0..3);
            let result = catch_unwind(AssertUnwindSafe(|| match op {
                0 => lhs &= &rhs,
                1 => lhs |= &rhs,
                _ => lhs ^= &rhs,
            }));
            assert!(result.is_err());
            assert_eq!(lhs, before);
        }
    }

    #[test]
    fn reductions_cover_complete_batches_and_partial_words() {
        for len in [511, 512, 513, 3583, 3584, 3585, 4095, 4096, 4097, 8193] {
            let ones = BitSet::ones(len);
            assert!(ones.all());
            assert_eq!(ones.count_ones(), len as u64);
            let mut zeros = BitSet::new(len);
            assert!(zeros.none());
            for i in [0, 63, 64, 255, 256, 511.min(len - 1), len - 1] {
                let mut changed = ones.clone();
                changed.set(i, false);
                assert!(!changed.all());
                assert_eq!(changed.count_ones(), len as u64 - 1);
                zeros.set(i, true);
                assert!(!zeros.none());
                assert_eq!(zeros.count_ones(), 1);
                zeros.set(i, false);
            }
            assert_eq!(zeros.count_ones(), 0);
        }
        for middle in [119, 120, 121, 511, 512, 513] {
            let mut bits = BitSet::ones((middle + 9) * 64);
            for first in 0..8 {
                let range = first * 64 + 7..(first + middle + 1) * 64 + 13;
                let len = range.len() as u64;
                assert_eq!(bits.count_ones_range(range.clone()), len);
                for i in [
                    range.start,
                    (first + 1) * 64,
                    (first + middle) * 64,
                    range.end - 1,
                ] {
                    bits.set(i, false);
                    assert_eq!(bits.count_ones_range(range.clone()), len - 1);
                    bits.set(i, true);
                }
            }
        }
    }

    #[test]
    fn ranges_match_boolean_slices() {
        let mut rng = Xorshift::default();
        for size in bitset_sizes(&mut rng) {
            let mut model = random_model(&mut rng, size);
            let mut bits = bitset(&model);
            for len in sample_usize(&mut rng, 64, 0..=size, 96) {
                let start = rng.random(0..=size - len);
                let range = start..start + len;
                let slice = &mut model[range.clone()];
                assert_eq!(bits.slice(range.clone()), bitset(slice));
                assert_eq!(
                    bits.count_ones_range(range.clone()),
                    slice.iter().filter(|&&b| b).count() as u64
                );
                for value in [false, true] {
                    let best = slice.split(|&b| b != value).map(<[_]>::len).max().unwrap();
                    assert_eq!(bits.longest_run(range.clone(), value), best);
                }
                if len == size || rng.random(0..2) == 0 {
                    bits.flip_range(range);
                    for bit in slice {
                        *bit = !*bit;
                    }
                } else {
                    let value = rng.random(0..2) == 0;
                    bits.fill_range(range, value);
                    slice.fill(value);
                }
                assert_eq!(bits, bitset(&model));
            }
            bits.fill_range(.., true);
            assert_eq!(bits, BitSet::ones(size));
        }

        // Each word holds one interior run, one bit longer than in the previous word.
        let bits: BitSet = (0..63 * 64)
            .map(|i| (1..=i / 64).contains(&(i % 64)))
            .collect();
        for len in 0..63 {
            assert_eq!(bits.longest_run(..(len + 1) * 64, true), len);
        }
    }

    #[test]
    fn permutations_match_slices() {
        let mut rng = Xorshift::default();
        for size in bitset_sizes(&mut rng) {
            let mut model = random_model(&mut rng, size);
            let mut bits = bitset(&model);
            model.reverse();
            bits.reverse();
            assert_eq!(bits, bitset(&model));
            for mid in sample_usize(&mut rng, 128, 0..=size, 64) {
                model.rotate_left(mid);
                bits.rotate_left(mid);
                assert_eq!(bits, bitset(&model));
                model.rotate_right(mid);
                bits.rotate_right(mid);
                assert_eq!(bits, bitset(&model));
            }
        }
    }

    #[test]
    fn bitwise_ranges_read_original_bits() {
        let mut rng = Xorshift::default();
        for size in bitset_sizes(&mut rng) {
            let model = random_model(&mut rng, size);
            let other = random_model(&mut rng, size + 1);
            let original = bitset(&model);
            for len in sample_usize(&mut rng, 2, 0..=size, 12) {
                let end = size - len;
                let start = rng.random(0..=end);
                for (start, dest) in [(end, 0), (end, start), (start, end)] {
                    let source = bitset(&other[..=start + len]);
                    let mut bits = original.clone();
                    bits.bitop_within(start..start + len, dest, |a, b| !a & b);
                    let mut expected = model.clone();
                    for i in 0..len {
                        expected[dest + i] = !model[dest + i] & model[start + i];
                    }
                    assert_eq!(bits, bitset(&expected));
                    bits.bitop_from(&source, start + 1..start + 1 + len, dest, |a, b| !a & b);
                    for i in 0..len {
                        expected[dest + i] = !expected[dest + i] & other[start + 1 + i];
                    }
                    assert_eq!(bits, bitset(&expected));
                }
            }
        }
    }
}
