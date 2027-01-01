#[cfg(target_arch = "x86_64")]
use super::simd;
use super::{SimdBackend, simd_backend};

#[repr(C, align(64))]
#[derive(Clone, Debug)]
struct PrefixBlock<T, const B: usize>([T; B]);

macro_rules! define_dary_prefix_sum_tree {
    (
        $name:ident,
        $value:ty,
        $branch:expr,
        $add_avx2:ident,
        $first_gt_avx2:ident,
        $add_avx512:ident,
        $first_gt_avx512:ident
    ) => {
        /// A cache-line-oriented d-ary tree for point updates, prefix sums, and prefix searches.
        ///
        /// `BinaryIndexedTree` has a denser layout and can be preferable for small workloads.
        /// Use this type for searches by cumulative weight, and `SimdBinaryIndexedTree`
        /// without searches.
        #[derive(Clone, Debug)]
        pub struct $name {
            levels: Vec<Vec<PrefixBlock<$value, $branch>>>,
            len: usize,
            total: $value,
            partition_valid: bool,
            #[cfg(target_arch = "x86_64")]
            backend: SimdBackend,
        }

        impl $name {
            pub fn new(len: usize) -> Self {
                Self::zeroed(len, simd_backend())
            }

            pub fn from_slice(values: &[$value]) -> Self {
                Self::build(values, simd_backend())
            }

            #[inline]
            pub fn len(&self) -> usize {
                self.len
            }

            #[inline]
            pub fn is_empty(&self) -> bool {
                self.len == 0
            }

            /// Adds `value` at `index`. Arithmetic is wrapping.
            #[inline]
            pub fn update(&mut self, index: usize, value: $value) {
                assert!(index < self.len);
                // SAFETY: the assertion checks the index.
                unsafe { self.add(index, value) };
                self.partition_valid &= self.total.checked_add(value).is_some();
                self.total = self.total.wrapping_add(value);
            }

            /// Replaces the value at `index`. Arithmetic is wrapping.
            #[inline]
            pub fn set(&mut self, index: usize, value: $value) {
                let previous = self.get(index);
                // SAFETY: get checked the index.
                unsafe { self.add(index, value.wrapping_sub(previous)) };
                self.partition_valid &= self
                    .total
                    .checked_sub(previous)
                    .and_then(|total| total.checked_add(value))
                    .is_some();
                self.total = self.total.wrapping_sub(previous).wrapping_add(value);
            }

            /// Returns the wrapping sum of `0..end`.
            #[inline]
            pub fn accumulate0(&self, mut end: usize) -> $value {
                assert!(end <= self.len);
                if end == self.len {
                    return self.total;
                }
                let mut result: $value = 0;
                for level in &self.levels {
                    let block = end / $branch;
                    let lane = end % $branch;
                    if lane != 0 {
                        // SAFETY: `end < len`; mapping it upward remains within every level.
                        let value = unsafe { level.get_unchecked(block).0.get_unchecked(lane - 1) };
                        result = result.wrapping_add(*value);
                    }
                    end = block;
                }
                result
            }

            /// Returns the wrapping sum of `0..=index`.
            #[inline]
            pub fn accumulate(&self, index: usize) -> $value {
                self.accumulate0(index + 1)
            }

            /// Returns the wrapping sum of `left..right`.
            #[inline]
            pub fn fold(&self, left: usize, right: usize) -> $value {
                assert!(left <= right && right <= self.len);
                if right == self.len {
                    return self.total.wrapping_sub(self.accumulate0(left));
                }
                let mut left = left;
                let mut right = right;
                let mut result: $value = 0;
                // Both endpoints are below len here; ancestors remain in the stored levels.
                for level in &self.levels {
                    if left == right {
                        break;
                    }
                    if right % $branch != 0 {
                        // SAFETY: the endpoint is below len and its lane is nonzero.
                        result = result.wrapping_add(unsafe {
                            *level
                                .get_unchecked(right / $branch)
                                .0
                                .get_unchecked(right % $branch - 1)
                        });
                    }
                    if left % $branch != 0 {
                        // SAFETY: the endpoint is below len and its lane is nonzero.
                        result = result.wrapping_sub(unsafe {
                            *level
                                .get_unchecked(left / $branch)
                                .0
                                .get_unchecked(left % $branch - 1)
                        });
                    }
                    left /= $branch;
                    right /= $branch;
                }
                result
            }

            #[inline]
            pub fn get(&self, index: usize) -> $value {
                assert!(index < self.len);
                let prefix = &self.levels[0][index / $branch].0;
                let lane = index % $branch;
                if lane == 0 {
                    prefix[0]
                } else {
                    prefix[lane].wrapping_sub(prefix[lane - 1])
                }
            }

            #[inline]
            pub fn fold_all(&self) -> $value {
                self.total
            }

            /// Returns the number of leading values whose inclusive prefix sum is at most `value`.
            ///
            /// # Panics
            ///
            /// Panics if a prefix sum has overflowed.
            #[inline]
            pub fn partition_point_acc(&self, value: $value) -> usize {
                self.partition_point_acc_with_sum(value).0
            }

            /// Returns the partition index and the sum of values before it.
            /// The index and overflow condition are the same as in `partition_point_acc`.
            #[inline]
            pub fn partition_point_acc_with_sum(&self, value: $value) -> (usize, $value) {
                assert!(self.partition_valid, "prefix sum overflowed");
                if value >= self.total {
                    return (self.len, self.total);
                }
                #[cfg(target_arch = "x86_64")]
                // SAFETY: the checks establish valid prefixes and value < total. Construction
                // selects a supported backend.
                return unsafe {
                    match self.backend {
                        SimdBackend::Scalar => self.partition_point_scalar(value),
                        SimdBackend::Avx2 => self.partition_point_avx2(value),
                        SimdBackend::Avx512 => self.partition_point_avx512(value),
                    }
                };
                #[cfg(not(target_arch = "x86_64"))]
                // SAFETY: the checks establish valid prefixes and value < total.
                unsafe {
                    self.partition_point_scalar(value)
                }
            }

            fn zeroed(len: usize, backend: SimdBackend) -> Self {
                let _ = &backend;
                let mut levels = Vec::new();
                let mut level_len = len;
                while level_len != 0 {
                    level_len = level_len.div_ceil($branch);
                    levels.push(vec![PrefixBlock([0; $branch]); level_len]);
                    if level_len == 1 {
                        break;
                    }
                }
                Self {
                    levels,
                    len,
                    total: 0,
                    partition_valid: true,
                    #[cfg(target_arch = "x86_64")]
                    backend,
                }
            }

            fn build(values: &[$value], backend: SimdBackend) -> Self {
                let _ = &backend;
                let mut levels = Vec::new();
                let mut partition_valid = true;
                let mut current = Vec::with_capacity(values.len().div_ceil($branch));
                let mut blocks = Vec::with_capacity(current.capacity());
                for chunk in values.chunks($branch) {
                    let mut prefix = [0; $branch];
                    let mut sum: $value = 0;
                    for (index, &value) in chunk.iter().enumerate() {
                        partition_valid &= sum.checked_add(value).is_some();
                        sum = sum.wrapping_add(value);
                        prefix[index] = sum;
                    }
                    prefix[chunk.len()..].fill(sum);
                    blocks.push(PrefixBlock(prefix));
                    current.push(sum);
                }
                if !blocks.is_empty() {
                    levels.push(blocks);
                }
                while current.len() > 1 {
                    let mut blocks = Vec::with_capacity(current.len().div_ceil($branch));
                    for chunk in current.chunks($branch) {
                        let mut prefix = [0; $branch];
                        let mut sum: $value = 0;
                        for (index, &value) in chunk.iter().enumerate() {
                            partition_valid &= sum.checked_add(value).is_some();
                            sum = sum.wrapping_add(value);
                            prefix[index] = sum;
                        }
                        prefix[chunk.len()..].fill(sum);
                        blocks.push(PrefixBlock(prefix));
                    }
                    current = blocks.iter().map(|block| block.0[$branch - 1]).collect();
                    levels.push(blocks);
                }
                Self {
                    levels,
                    len: values.len(),
                    total: current.first().copied().unwrap_or(0),
                    partition_valid,
                    #[cfg(target_arch = "x86_64")]
                    backend,
                }
            }

            /// # Safety
            /// `index < self.len`.
            #[inline]
            unsafe fn add(&mut self, index: usize, value: $value) {
                #[cfg(target_arch = "x86_64")]
                // SAFETY: the caller bounds the index, and construction selects the backend.
                unsafe {
                    match self.backend {
                        SimdBackend::Scalar => self.add_scalar(index, value),
                        SimdBackend::Avx2 => self.add_avx2(index, value),
                        SimdBackend::Avx512 => self.add_avx512(index, value),
                    }
                }
                #[cfg(not(target_arch = "x86_64"))]
                // SAFETY: the caller bounds the index.
                unsafe {
                    self.add_scalar(index, value)
                };
            }

            /// # Safety
            /// `index < self.len`.
            #[inline(always)]
            unsafe fn add_scalar(&mut self, index: usize, value: $value) {
                // SAFETY: the caller bounds the index.
                unsafe {
                    self.add_by(index, value, |prefix, lane, value| {
                        for prefix in &mut prefix[lane..] {
                            *prefix = prefix.wrapping_add(value);
                        }
                    });
                }
            }

            /// # Safety
            /// `index < self.len`, and AVX2 is supported.
            #[cfg(target_arch = "x86_64")]
            #[target_feature(enable = "avx2")]
            unsafe fn add_avx2(&mut self, index: usize, value: $value) {
                // SAFETY: the caller bounds the index.
                unsafe {
                    self.add_by(index, value, |prefix, lane, value| {
                        simd::$add_avx2(prefix, lane, value)
                    })
                };
            }

            /// # Safety
            /// `index < self.len`, and AVX-512F is supported.
            #[cfg(target_arch = "x86_64")]
            #[target_feature(enable = "avx512f")]
            unsafe fn add_avx512(&mut self, index: usize, value: $value) {
                // SAFETY: the caller bounds the index.
                unsafe {
                    self.add_by(index, value, |prefix, lane, value| {
                        simd::$add_avx512(prefix, lane, value)
                    })
                };
            }

            /// # Safety
            /// `index < self.len`.
            #[inline(always)]
            unsafe fn add_by(
                &mut self,
                mut index: usize,
                value: $value,
                mut edit: impl FnMut(&mut [$value; $branch], usize, $value),
            ) {
                for level in &mut self.levels {
                    let block = index / $branch;
                    let lane = index % $branch;
                    // SAFETY: the supplied index is valid and each block maps to a stored parent.
                    let prefix = &mut unsafe { level.get_unchecked_mut(block) }.0;
                    edit(prefix, lane, value);
                    index = block;
                }
            }

            /// # Safety
            /// Prefixes have not overflowed, `value < self.total`, and `first_gt` returns
            /// the first lane strictly greater than the remaining value.
            #[inline(always)]
            unsafe fn partition_point_by<F>(
                &self,
                mut value: $value,
                mut first_gt: F,
            ) -> (usize, $value)
            where
                F: FnMut(&[$value; $branch], $value) -> usize,
            {
                let original = value;
                let mut node = 0;
                for level in self.levels.iter().rev() {
                    // SAFETY: `value < total` and non-overflowing prefixes select a real child at
                    // every level.
                    let prefix = &unsafe { level.get_unchecked(node) }.0;
                    let lane = first_gt(prefix, value);
                    if lane != 0 {
                        // SAFETY: the selected lane is in this real block.
                        value = value.wrapping_sub(unsafe { *prefix.get_unchecked(lane - 1) });
                    }
                    node = node * $branch + lane;
                }
                (node.min(self.len), original - value)
            }

            /// # Safety
            /// Prefixes have not overflowed and `value < self.total`.
            #[inline(always)]
            unsafe fn partition_point_scalar(&self, value: $value) -> (usize, $value) {
                // SAFETY: the caller guarantees the prefix invariant and bounds the value.
                unsafe {
                    self.partition_point_by(value, |prefix, value| {
                        prefix.partition_point(|&sum| sum <= value)
                    })
                }
            }

            /// # Safety
            /// Prefixes have not overflowed, `value < self.total`, and AVX2 is supported.
            #[cfg(target_arch = "x86_64")]
            #[target_feature(enable = "avx2")]
            unsafe fn partition_point_avx2(&self, value: $value) -> (usize, $value) {
                // SAFETY: the caller guarantees the prefix invariant and bounds the value.
                unsafe {
                    self.partition_point_by(value, |prefix, value| {
                        simd::$first_gt_avx2(prefix, value)
                    })
                }
            }

            /// # Safety
            /// Prefixes have not overflowed, `value < self.total`, and AVX-512F is supported.
            #[cfg(target_arch = "x86_64")]
            #[target_feature(enable = "avx512f")]
            unsafe fn partition_point_avx512(&self, value: $value) -> (usize, $value) {
                // SAFETY: the caller guarantees the prefix invariant and bounds the value.
                unsafe {
                    self.partition_point_by(value, |prefix, value| {
                        simd::$first_gt_avx512(prefix, value)
                    })
                }
            }
        }
    };
}

define_dary_prefix_sum_tree!(
    DaryPrefixSumTreeU32,
    u32,
    16,
    add_suffix_u32x16_avx2,
    first_gt_u32x16_avx2,
    add_suffix_u32x16_avx512,
    first_gt_u32x16_avx512
);
define_dary_prefix_sum_tree!(
    DaryPrefixSumTreeU64,
    u64,
    8,
    add_suffix_u64x8_avx2,
    first_gt_u64x8_avx2,
    add_suffix_u64x8_avx512,
    first_gt_u64x8_avx512
);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::Xorshift;
    #[cfg(target_arch = "x86_64")]
    use crate::tools::avx512_supported;

    #[cfg(target_arch = "x86_64")]
    fn backends() -> Vec<SimdBackend> {
        let mut result = vec![SimdBackend::Scalar];
        if is_x86_feature_detected!("avx2") {
            result.push(SimdBackend::Avx2);
        }
        if avx512_supported() {
            result.push(SimdBackend::Avx512);
        }
        result
    }

    #[cfg(not(target_arch = "x86_64"))]
    fn backends() -> Vec<SimdBackend> {
        vec![SimdBackend::Scalar]
    }

    #[test]
    fn test_dary_prefix_sum_tree() {
        let mut rng = Xorshift::default();
        for len in [0, 1, 7, 8, 15, 16, 17, 255, 256, 257, 4095, 4096, 4097] {
            let values: Vec<_> = (0..len).map(|_| rng.rand(8) as u32).collect();
            for backend in backends() {
                let mut actual = DaryPrefixSumTreeU32::build(&values, backend);
                let wide_values: Vec<_> =
                    values.iter().map(|&value| (value as u64) << 32).collect();
                let mut wide = DaryPrefixSumTreeU64::build(&wide_values, backend);
                let mut expected = values.clone();
                for step in 0..500 {
                    if len != 0 {
                        let index = rng.rand(len as u64) as usize;
                        if step % 3 == 0 {
                            let value = rng.rand(32) as u32;
                            actual.set(index, value);
                            wide.set(index, (value as u64) << 32);
                            expected[index] = value;
                        } else {
                            let value = rng.rand(8) as u32;
                            actual.update(index, value);
                            wide.update(index, (value as u64) << 32);
                            expected[index] += value;
                        }
                    }
                    for end in [0, len / 2, len] {
                        assert_eq!(actual.accumulate0(end), expected[..end].iter().sum());
                    }
                    if len != 0 {
                        let left = rng.rand(len as u64) as usize;
                        let right = left + rng.rand((len - left + 1) as u64) as usize;
                        assert_eq!(actual.fold(left, right), expected[left..right].iter().sum());
                        assert_eq!(actual.get(left), expected[left]);
                    }
                    let mut sum = 0;
                    let prefix: Vec<_> = expected
                        .iter()
                        .map(|&value| {
                            sum += value;
                            sum
                        })
                        .collect();
                    for value in [0, sum / 2, sum, u32::MAX] {
                        let index = prefix.partition_point(|&prefix| prefix <= value);
                        let before: u32 = expected[..index].iter().sum();
                        assert_eq!(actual.partition_point_acc(value), index);
                        assert_eq!(actual.partition_point_acc_with_sum(value), (index, before));
                        assert_eq!(wide.partition_point_acc((value as u64) << 32), index);
                        assert_eq!(
                            wide.partition_point_acc_with_sum((value as u64) << 32),
                            (index, (before as u64) << 32)
                        );
                    }
                }
            }
        }

        for len in [1, 7, 8, 9, 15, 16, 17, 255, 256, 257, 4095, 4096, 4097] {
            let mut values = vec![0; len];
            let mut wide_values = vec![0; len];
            values[len / 2] = u32::MAX;
            wide_values[len / 2] = u64::MAX;
            for backend in backends() {
                let actual = DaryPrefixSumTreeU32::build(&values, backend);
                let wide = DaryPrefixSumTreeU64::build(&wide_values, backend);
                for value in [0, u32::MAX / 2, u32::MAX - 1] {
                    assert_eq!(actual.partition_point_acc_with_sum(value), (len / 2, 0));
                    assert_eq!(
                        wide.partition_point_acc_with_sum((value as u64) << 32),
                        (len / 2, 0)
                    );
                }
                assert_eq!(
                    actual.partition_point_acc_with_sum(u32::MAX),
                    (len, u32::MAX)
                );
                assert_eq!(wide.partition_point_acc_with_sum(u64::MAX), (len, u64::MAX));
            }
        }

        for backend in backends() {
            let high = 1u32 << 31;
            let actual = DaryPrefixSumTreeU32::build(&[high, 0, high - 1], backend);
            for value in [high, high + 1, u32::MAX - 1] {
                assert_eq!(actual.partition_point_acc_with_sum(value), (2, high));
            }
            let high = 1u64 << 63;
            let actual = DaryPrefixSumTreeU64::build(&[high, 0, high - 1], backend);
            for value in [high, high + 1, u64::MAX - 1] {
                assert_eq!(actual.partition_point_acc_with_sum(value), (2, high));
            }
        }

        let values: Vec<_> = (0..513).map(|_| rng.rand(16)).collect();
        for backend in backends() {
            let mut actual = DaryPrefixSumTreeU64::build(&values, backend);
            let mut expected = values.clone();
            for step in 0..1000 {
                let index = rng.rand(expected.len() as u64) as usize;
                let value = rng.rand64();
                if step % 2 == 0 {
                    actual.set(index, value);
                    expected[index] = value;
                } else {
                    actual.update(index, value);
                    expected[index] = expected[index].wrapping_add(value);
                }
                assert_eq!(actual.get(index), expected[index]);
                let end = rng.rand(expected.len() as u64 + 1) as usize;
                let start = rng.rand(end as u64 + 1) as usize;
                assert_eq!(
                    actual.fold(start, end),
                    expected[start..end]
                        .iter()
                        .copied()
                        .fold(0, u64::wrapping_add)
                );
                assert_eq!(
                    actual.accumulate0(end),
                    expected[..end].iter().copied().fold(0, u64::wrapping_add)
                );
            }
            assert_eq!(
                actual.fold_all(),
                expected.iter().copied().fold(0, u64::wrapping_add)
            );
        }
    }
}
