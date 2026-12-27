use std::{cmp::Ordering, ptr::copy_nonoverlapping};

/// The byte order must agree with `Ord`.
pub trait RadixSortKey: Copy + Ord {
    const BYTES: usize;
    fn radix_byte(self, byte: usize) -> usize;
}

macro_rules! unsigned_radix_sort_key {
    ($($t:ty),* $(,)?) => {
        $(
            impl RadixSortKey for $t {
                const BYTES: usize = (<$t>::BITS / 8) as usize;

                fn radix_byte(self, byte: usize) -> usize {
                    ((self >> (byte * 8)) & 0xff) as usize
                }
            }
        )*
    };
}

macro_rules! signed_radix_sort_key {
    ($($t:ty => $u:ty),* $(,)?) => {
        $(
            impl RadixSortKey for $t {
                const BYTES: usize = (<$t>::BITS / 8) as usize;

                fn radix_byte(self, byte: usize) -> usize {
                    let key = self as $u ^ (1 << (<$t>::BITS - 1));
                    ((key >> (byte * 8)) & 0xff) as usize
                }
            }
        )*
    };
}

unsigned_radix_sort_key!(u8, u16, u32, u64, u128, usize);

signed_radix_sort_key!(
    i8 => u8,
    i16 => u16,
    i32 => u32,
    i64 => u64,
    i128 => u128,
    isize => usize,
);

pub trait SliceSortExt<T> {
    fn bubble_sort(&mut self)
    where
        T: Ord;
    fn bubble_sort_by<F>(&mut self, compare: F)
    where
        F: FnMut(&T, &T) -> Ordering;
    fn merge_sort(&mut self)
    where
        T: Ord;
    fn merge_sort_by<F>(&mut self, compare: F)
    where
        F: FnMut(&T, &T) -> Ordering;
    fn insertion_sort(&mut self)
    where
        T: Ord;
    fn insertion_sort_by<F>(&mut self, compare: F)
    where
        F: FnMut(&T, &T) -> Ordering;
    fn radix_sort_by_key<K>(&mut self, key: impl FnMut(&T) -> K)
    where
        T: Clone,
        K: RadixSortKey;
}

impl<T> SliceSortExt<T> for [T] {
    fn bubble_sort(&mut self)
    where
        T: Ord,
    {
        bubble_sort(self, |a, b| a.lt(b));
    }
    fn bubble_sort_by<F>(&mut self, mut compare: F)
    where
        F: FnMut(&T, &T) -> Ordering,
    {
        bubble_sort(self, |a, b| compare(a, b) == Ordering::Less);
    }
    fn merge_sort(&mut self)
    where
        T: Ord,
    {
        merge_sort(self, |a, b| a.lt(b));
    }
    fn merge_sort_by<F>(&mut self, mut compare: F)
    where
        F: FnMut(&T, &T) -> Ordering,
    {
        merge_sort(self, |a, b| compare(a, b) == Ordering::Less);
    }
    fn insertion_sort(&mut self)
    where
        T: Ord,
    {
        insertion_sort(self, |a, b| a.lt(b));
    }
    fn insertion_sort_by<F>(&mut self, mut compare: F)
    where
        F: FnMut(&T, &T) -> Ordering,
    {
        insertion_sort(self, |a, b| compare(a, b) == Ordering::Less);
    }
    fn radix_sort_by_key<K>(&mut self, key: impl FnMut(&T) -> K)
    where
        T: Clone,
        K: RadixSortKey,
    {
        // Radix passes keep positions in 32 bits to halve the histograms.
        if u32::try_from(self.len()).is_err() {
            self.sort_by_key(key);
            return;
        }
        if K::BYTES == 4 && self.len() >= 1024 {
            radix_sort_32(self, key);
            return;
        }
        if K::BYTES != 8 {
            // On short slices, clearing and scanning the histograms costs more than a comparison sort.
            if self.len() <= 8 * K::BYTES * K::BYTES {
                self.sort_by_key(key);
            } else {
                radix_sort_by_key::<256, _, _>(self, key, K::BYTES, K::radix_byte);
            }
            return;
        }
        let mut key = key;
        let mut word = move |x: &T| {
            let k = key(x);
            u64::from_le_bytes(std::array::from_fn(|i| k.radix_byte(i) as u8))
        };
        if self.len() <= 1024 {
            self.sort_by_key(word);
            return;
        }
        let (mut lo, mut hi) = (u64::MAX, 0);
        for x in self.iter() {
            let k = word(x);
            lo = lo.min(k);
            hi = hi.max(k);
        }
        if lo == hi {
            return;
        }
        let bits = 64 - (hi - lo).leading_zeros() as usize;
        let passes = bits.div_ceil(11);
        // Prefer fewer buckets when both widths take the same number of passes.
        if bits <= passes * 10 {
            radix_sort_by_key::<1024, _, _>(self, word, passes, |k, i| {
                (k.wrapping_sub(lo) >> (10 * i)) as usize & 1023
            });
        } else {
            radix_sort_by_key::<2048, _, _>(self, word, passes, |k, i| {
                (k.wrapping_sub(lo) >> (11 * i)) as usize & 2047
            });
        }
    }
}

#[inline]
fn radix_sort_by_key<const R: usize, T, K>(
    values: &mut [T],
    mut key: impl FnMut(&T) -> K,
    passes: usize,
    digit: impl Fn(K, usize) -> usize,
) where
    T: Clone,
    K: Copy,
{
    let mut histograms = vec![[0u32; R]; passes];
    for value in values.iter() {
        let key = key(value);
        for (pass, histogram) in histograms.iter_mut().enumerate() {
            histogram[digit(key, pass)] += 1;
        }
    }
    for histogram in histograms.iter_mut() {
        let mut position = 0;
        for count in histogram.iter_mut() {
            let next = position + *count;
            *count = position;
            position = next;
        }
    }
    let mut ends = [values.len() as u32; R];
    ends[..R - 1].copy_from_slice(&histograms[0][1..]);
    let mut buffer = Vec::with_capacity(values.len());
    {
        let spare = buffer.spare_capacity_mut();
        let positions = &mut histograms[0];
        for value in values.iter() {
            let bucket = digit(key(value), 0);
            let position = &mut positions[bucket];
            assert!(*position < ends[bucket]);
            spare[*position as usize].write(value.clone());
            *position += 1;
        }
    }
    // Every bucket filled its disjoint range completely.
    unsafe { buffer.set_len(values.len()) };
    for (pass, positions) in histograms.iter_mut().enumerate().skip(1) {
        macro_rules! distribute {
            ($source:expr, $destination:expr) => {{
                let source = $source;
                let destination = $destination;
                for value in source {
                    let bucket = digit(key(value), pass);
                    let position = &mut positions[bucket];
                    destination[*position as usize].clone_from(value);
                    *position += 1;
                }
            }};
        }
        if pass % 2 == 0 {
            distribute!(&*values, &mut buffer);
        } else {
            distribute!(&buffer, &mut *values);
        }
    }
    if passes % 2 == 1 {
        values.clone_from_slice(&buffer);
    }
}

fn radix_sort_32<T, K>(values: &mut [T], mut key: impl FnMut(&T) -> K)
where
    T: Clone,
    K: RadixSortKey,
{
    let mut word = |x: &T| {
        let k = key(x);
        u32::from_le_bytes(std::array::from_fn(|i| k.radix_byte(i) as u8))
    };
    // The fixed three digits keep all histograms within 20 KiB.
    let mut low = [0u32; 1024];
    let mut mid = [0u32; 2048];
    let mut high = [0u32; 2048];
    for x in values.iter() {
        let k = word(x) as usize;
        low[k & 1023] += 1;
        mid[k >> 10 & 2047] += 1;
        high[k >> 21] += 1;
    }
    for histogram in [&mut low[..], &mut mid[..], &mut high[..]] {
        let mut pos = 0;
        for count in histogram {
            let next = pos + *count;
            *count = pos;
            pos = next;
        }
    }
    let mut buffer = values.to_vec();
    let mut distribute = |src: &[T], dst: &mut [T], positions: &mut [u32], shift: usize| {
        for x in src {
            let digit = (word(x) as usize >> shift) & (positions.len() - 1);
            let pos = &mut positions[digit];
            dst[*pos as usize].clone_from(x);
            *pos += 1;
        }
    };
    distribute(values, &mut buffer, &mut low, 0);
    distribute(&buffer, values, &mut mid, 10);
    distribute(values, &mut buffer, &mut high, 21);
    values.clone_from_slice(&buffer);
}

fn bubble_sort<T, F>(v: &mut [T], mut is_less: F)
where
    F: FnMut(&T, &T) -> bool,
{
    let len = v.len();
    if len <= 1 {
        return;
    }
    for i in 0..len - 1 {
        for j in 0..len - i - 1 {
            unsafe {
                if is_less(v.get_unchecked(j + 1), v.get_unchecked(j)) {
                    v.swap(j, j + 1);
                }
            }
        }
    }
}

unsafe fn merge<T, F>(v: &mut [T], mid: usize, buf: *mut T, is_less: &mut F)
where
    F: FnMut(&T, &T) -> bool,
{
    unsafe {
        let len = v.len();
        let v = v.as_mut_ptr();
        let (v_mid, v_end) = (v.add(mid), v.add(len));

        copy_nonoverlapping(v, buf, mid);
        let mut guard = MergeGuard {
            start: buf,
            dest: v,
            len: mid,
        };
        let mut right = v_mid;
        while guard.len != 0 && right < v_end {
            let to_copy = if is_less(&*right, &*guard.start) {
                get_and_increment(&mut right)
            } else {
                guard.len -= 1;
                get_and_increment(&mut guard.start)
            };
            copy_nonoverlapping(to_copy, get_and_increment(&mut guard.dest), 1);
        }
    }

    // The buffered values fill the hole on normal return and comparator unwinding.
    struct MergeGuard<T> {
        start: *mut T,
        dest: *mut T,
        len: usize,
    }
    impl<T> Drop for MergeGuard<T> {
        fn drop(&mut self) {
            unsafe { copy_nonoverlapping(self.start, self.dest, self.len) };
        }
    }

    unsafe fn get_and_increment<T>(ptr: &mut *mut T) -> *mut T {
        let old = *ptr;
        *ptr = unsafe { ptr.offset(1) };
        old
    }
}

fn merge_sort<T, F>(v: &mut [T], mut is_less: F)
where
    F: FnMut(&T, &T) -> bool,
{
    let len = v.len();
    if len <= 1 {
        return;
    }
    let mut buf = Vec::with_capacity(len / 2);
    let mut runs: Vec<Run> = vec![];
    let mut end = len;
    while end > 0 {
        let start = end - 1;
        let mut left = Run {
            start,
            len: end - start,
        };
        end = start;

        while let Some(right) = runs.pop_if(|right| left.start == 0 || right.len <= left.len) {
            unsafe {
                merge(
                    &mut v[left.start..right.start + right.len],
                    left.len,
                    buf.as_mut_ptr(),
                    &mut is_less,
                );
            }
            left = Run {
                start: left.start,
                len: left.len + right.len,
            };
        }
        runs.push(left);
    }

    debug_assert!(runs.len() == 1 && runs[0].start == 0 && runs[0].len == len);

    #[derive(Clone, Copy)]
    struct Run {
        start: usize,
        len: usize,
    }
}

fn insertion_sort<T, F>(v: &mut [T], mut is_less: F)
where
    F: FnMut(&T, &T) -> bool,
{
    for i in 1..v.len() {
        let x = &v[i];
        let p = v[..i].partition_point(|y| is_less(y, x));
        v[p..=i].rotate_right(1);
    }
}

#[cfg(kani)]
mod verification {
    use super::*;

    #[kani::proof]
    #[kani::unwind(6)]
    fn proof_merge_sort() {
        let keys: [u8; 4] = kani::any();
        let mut values = keys;
        values.merge_sort();
        for pair in values.windows(2) {
            kani::assert(
                pair[0] <= pair[1],
                "For four arbitrary u8 values, merge sort returns values in ascending order",
            );
        }
        let value: u8 = kani::any();
        kani::assert(
            values.iter().filter(|&&x| x == value).count()
                == keys.iter().filter(|&&x| x == value).count(),
            "For four arbitrary u8 values and every possible u8 value, merge sort preserves its multiplicity",
        );
        kani::cover!(keys[0] > keys[1] && keys[1] > keys[2] && keys[2] > keys[3]);
        kani::cover!(keys[0] == keys[1] && keys[1] == keys[2] && keys[2] == keys[3]);
    }

    #[kani::proof]
    #[kani::unwind(17)]
    fn proof_signed_radix_key() {
        let a: i128 = kani::any();
        let b: i128 = kani::any();
        let (mut key_a, mut key_b) = (0u128, 0u128);
        for byte in 0..i128::BYTES {
            key_a |= (a.radix_byte(byte) as u128) << (8 * byte);
            key_b |= (b.radix_byte(byte) as u128) << (8 * byte);
        }
        kani::assert(
            a.cmp(&b) == key_a.cmp(&key_b),
            "For every pair of i128 values, the sixteen radix bytes preserve signed numeric ordering and equality",
        );
        kani::cover!(a == i128::MIN && b == i128::MAX);
        kani::cover!(a == -1 && b == 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::{
        Xorshift, spec,
        testutil::{exhaustive_sequences, integer_cases, sample_usize, sequence_cases},
    };

    #[test]
    fn test_bubble_sort_prefix() {
        for values in exhaustive_sequences([0u8, 1, u8::MAX - 1, u8::MAX], 0..=4) {
            for len in 0..=values.len() {
                let mut expected = values.clone();
                expected[..len].sort();
                let mut actual = values.clone();
                actual[..len].bubble_sort();
                assert_eq!(actual, expected);
            }
        }
    }

    #[test]
    fn test_comparison_sorts() {
        let mut rng = Xorshift::default();
        for values in sequence_cases(&mut rng, -1000..=1000, 0..=3072) {
            let mut expected = values.clone();
            expected.sort();
            let mut actual = values.clone();
            actual.bubble_sort();
            assert_eq!(actual, expected);
            let mut actual = values.clone();
            actual.merge_sort();
            assert_eq!(actual, expected);
            let mut actual = values;
            actual.insertion_sort();
            assert_eq!(actual, expected);
        }
    }

    #[test]
    fn test_large_comparison_sorts() {
        let mut rng = Xorshift::default();
        for n in sample_usize(&mut rng, 16, 0..=100_000, 10) {
            let values: Vec<i32> = rng.random(spec(..).vec(n));
            let mut expected = values.clone();
            expected.sort();
            let mut actual = values.clone();
            actual.merge_sort();
            assert_eq!(actual, expected);
            let mut actual = values;
            actual.insertion_sort();
            assert_eq!(actual, expected);
        }
    }

    #[test]
    fn test_radix_sort() {
        let mut rng = Xorshift::default();
        macro_rules! test_types {
            ($($t:ty),* $(,)?) => {
                $(
                    let lengths = [0, 1, 2, 8, 9, 32, 33, 128, 129, 255, 256, 257, 1023, 1024, 1025, 2047, 2048, 2049, 4096];
                    let random: [usize; 20] = std::array::from_fn(|_| rng.random(0..1000));
                    let edges: Vec<_> = integer_cases(<$t>::MIN..=<$t>::MAX).collect();
                    for n in lengths.into_iter().chain(random) {
                        let mut actual: Vec<($t, usize)> =
                            rng.random_iter(..).take(n).zip(0..).collect();
                        let keys = edges.iter().rev().chain(&edges);
                        for ((key, _), &edge) in actual.iter_mut().step_by(2).zip(keys) {
                            *key = edge;
                        }
                        let mut expected = actual.clone();
                        actual.radix_sort_by_key(|&(key, _)| key);
                        expected.sort_by_key(|&(key, _)| key);
                        assert_eq!(actual, expected);
                    }
                )*
            };
        }
        test_types!(u8, u16, u32, u64, u128, usize);
        test_types!(i8, i16, i32, i64, i128, isize);
        for n in [0, 1, 1024, 1025, 2048, 2049, 10000] {
            for mask in [0, 63, (1 << 20) - 1, 1 << 63, u64::MAX] {
                let mut a: Vec<_> = (0..n).map(|i| (rng.rand64() | !mask, i)).collect();
                let mut expected = a.clone();
                expected.sort_by_key(|p| p.0);
                a.radix_sort_by_key(|p| p.0);
                assert_eq!(a, expected);
            }
        }
        for _ in 0..20 {
            let n = rng.random(0..1000);
            let mut actual: Vec<_> = rng
                .random_iter(0u32..64)
                .take(n)
                .zip(0..)
                .map(|(key, index)| (key, index.to_string()))
                .collect();
            let mut expected = actual.clone();
            actual.radix_sort_by_key(|value| value.0);
            expected.sort_by_key(|value| value.0);
            assert_eq!(actual, expected);
        }
    }
}
