#[cfg(target_arch = "x86_64")]
use super::prefetch_block;
use super::{Commutative, Invertible, SimdMonoid, simd_monoid};
use super::{SimdBackend, advise_huge_pages, simd_backend};

#[codesnip::entry("SimdBinaryIndexedTree")]
pub use self::simd_fenwick_tree::{SimdBinaryIndexedTree, SimdFenwickGroup, SimdFenwickKernel};

#[codesnip::entry("SimdBinaryIndexedTree", include("avx_helper", "_huge_pages"))]
mod simd_fenwick_tree {
    #[cfg(target_arch = "x86_64")]
    use super::prefetch_block;
    use super::{SimdBackend, advise_huge_pages, simd_backend};
    use std::fmt::{self, Debug, Formatter};

    /// Block operations for a binary indexed tree over a commutative monoid.
    ///
    /// B is a power of two greater than one. The sum of each full block is a value
    /// at the next level. `block` receives the values except the last one of a full
    /// block and consumes them all. `add` adds to the value at lane, which may be that
    /// last one.
    /// `prefix` combines the first end values; prefix(0) is unit.
    /// A kernel may store local Fenwick cells or cached prefixes.
    ///
    /// # Safety
    /// ISA is 0 (portable), 1 (AVX2), or 2 (AVX-512F/DQ/CD/BW/VL), supported by the CPU.
    /// Additional instructions require the kernel's own check. Unsafe methods receive
    /// lane < B or end < B. Portable implementations must work on non-x86 targets.
    pub trait SimdFenwickKernel {
        const B: usize;
        type Key;
        type Output;
        type Value: Copy;
        type Block;
        fn unit() -> Self::Value;
        fn encode(key: Self::Key) -> Self::Value;
        fn decode(value: Self::Value) -> Self::Output;
        fn combine(left: Self::Value, right: Self::Value) -> Self::Value;
        fn block(values: impl Iterator<Item = Self::Value>) -> Self::Block;
        /// # Safety
        /// ISA and lane must satisfy the block contract.
        unsafe fn add<const ISA: u8>(block: &mut Self::Block, lane: usize, value: Self::Value);
        /// # Safety
        /// ISA and end must satisfy the block contract.
        unsafe fn prefix<const ISA: u8>(block: &Self::Block, end: usize) -> Self::Value;
    }

    /// Inverses for range folds and replacement of individual values.
    pub trait SimdFenwickGroup: SimdFenwickKernel {
        fn inverse(value: Self::Value) -> Self::Value;
    }

    /// Point additions and prefix folds over a commutative monoid, with range folds
    /// and point assignments for groups. Each operation visits O(log_B n) blocks.
    ///
    /// This is the fastest tree for additions and range sums of integers, with
    /// `SimdAddI32` or `SimdAddI64` and about 16n/15 values. `BinaryIndexedTree` uses
    /// less memory, `DarySegmentTree` folds all elements in O(1), and
    /// `DaryPrefixSumTreeU32` and `DaryPrefixSumTreeU64` search unsigned sums.
    pub struct SimdBinaryIndexedTree<K>
    where
        K: SimdFenwickKernel,
    {
        blocks: Box<[K::Block]>,
        // Each address points into blocks. Access uses the current borrow of that
        // allocation, and cloning rebases the addresses onto the new allocation.
        starts: Box<[usize]>,
        len: usize,
        backend: SimdBackend,
    }
    impl<K> Clone for SimdBinaryIndexedTree<K>
    where
        K: SimdFenwickKernel<Block: Clone>,
    {
        fn clone(&self) -> Self {
            let blocks = self.blocks.clone();
            let starts = self
                .starts
                .iter()
                .map(|&address| {
                    let offset = address - self.blocks.as_ptr().addr();
                    blocks.as_ptr().addr() + offset
                })
                .collect();
            Self {
                blocks,
                starts,
                len: self.len,
                backend: self.backend,
            }
        }
    }
    impl<K> Debug for SimdBinaryIndexedTree<K>
    where
        K: SimdFenwickKernel<Block: Debug>,
    {
        fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
            f.debug_struct("SimdBinaryIndexedTree")
                .field("blocks", &self.blocks)
                .field("len", &self.len)
                .field("backend", &self.backend)
                .finish()
        }
    }
    impl<K> SimdBinaryIndexedTree<K>
    where
        K: SimdFenwickKernel,
    {
        pub fn new(len: usize) -> Self {
            Self::from_values(std::iter::repeat_n(K::unit(), len))
        }
        pub fn from_keys(keys: impl ExactSizeIterator<Item = K::Key>) -> Self {
            Self::from_values(keys.map(K::encode))
        }
        /// Builds from kernel values, including differences of encoded keys.
        pub fn from_values(values: impl ExactSizeIterator<Item = K::Value>) -> Self {
            assert!(K::B >= 2 && K::B.is_power_of_two());
            let len = values.len();
            let mut count = len.div_ceil(K::B);
            let mut depth = usize::from(len != 0);
            let mut width = len / K::B;
            while width != 0 {
                width /= K::B;
                count += width + 1;
                depth += 1;
            }
            let mut offsets = Vec::with_capacity(depth);
            let mut blocks = Vec::with_capacity(count);
            advise_huge_pages(&mut blocks);
            if len < K::B {
                if len != 0 {
                    offsets.push(0);
                    blocks.push(K::block(values));
                }
            } else {
                let mut upper = Self::build_level(len, values, &mut blocks, &mut offsets);
                while !upper.is_empty() {
                    upper = Self::build_level(
                        upper.len(),
                        upper.into_iter(),
                        &mut blocks,
                        &mut offsets,
                    );
                }
            }
            // A user kernel may skip elements of its iterator, including entire child blocks.
            assert_eq!(blocks.len(), count, "kernel skipped block totals");
            let blocks = blocks.into_boxed_slice();
            for offset in &mut offsets {
                *offset += blocks.as_ptr().addr();
            }
            Self {
                blocks,
                starts: offsets.into_boxed_slice(),
                len,
                backend: simd_backend(),
            }
        }
        pub fn len(&self) -> usize {
            self.len
        }
        pub fn is_empty(&self) -> bool {
            self.len == 0
        }

        pub fn update(&mut self, index: usize, value: K::Key) {
            self.update_value(index, K::encode(value));
        }
        /// Adds a value in the kernel representation, for example an inverse.
        pub fn update_value(&mut self, index: usize, value: K::Value) {
            assert!(index < self.len);
            // SAFETY: the assertion checks the index.
            unsafe { self.add_values([index], [value], self.starts.len()) };
        }
        /// Adds `value` at `left` and its inverse at `right`. The indices may coincide.
        pub fn update_inverse_pair(&mut self, left: usize, right: usize, value: K::Value)
        where
            K: SimdFenwickGroup,
        {
            assert!(left < self.len && right < self.len);
            // The changes cancel above the highest differing digit. For equal
            // indices they cancel in the leaf, so visiting one level suffices.
            let depth = (((left ^ right) | 1).ilog2() / K::B.trailing_zeros() + 1) as usize;
            // SAFETY: both indices are valid and their differing digits fit in the tree.
            unsafe { self.add_values([left, right], [value, K::inverse(value)], depth) };
        }
        pub fn accumulate0(&self, end: usize) -> K::Output {
            assert!(end <= self.len);
            // SAFETY: the assertion bounds the endpoint.
            K::decode(unsafe { self.prefixes([end])[0] })
        }
        pub fn accumulate(&self, index: usize) -> K::Output {
            assert!(index < self.len);
            self.accumulate0(index + 1)
        }
        /// Inclusive prefixes at several indices, in the kernel representation.
        pub fn accumulate_values<const N: usize>(&self, indices: [usize; N]) -> [K::Value; N] {
            assert!(indices.iter().all(|&i| i < self.len));
            // SAFETY: all inclusive indices are in bounds.
            unsafe { self.prefixes(indices.map(|i| i + 1)) }
        }
        pub fn fold(&self, left: usize, right: usize) -> K::Output
        where
            K: SimdFenwickGroup,
        {
            assert!(left <= right && right <= self.len);
            // SAFETY: the assertion bounds both endpoints.
            let [l, r] = unsafe { self.prefixes([left, right]) };
            K::decode(K::combine(K::inverse(l), r))
        }
        pub fn get(&self, index: usize) -> K::Output
        where
            K: SimdFenwickGroup,
        {
            assert!(index < self.len);
            // SAFETY: the assertion checks the index.
            K::decode(unsafe { self.point_value(index) })
        }
        pub fn set(&mut self, index: usize, value: K::Key)
        where
            K: SimdFenwickGroup,
        {
            assert!(index < self.len);
            // SAFETY: the assertion checks the index.
            let old = unsafe { self.point_value(index) };
            let delta = K::combine(K::inverse(old), K::encode(value));
            // SAFETY: the assertion checks the index.
            unsafe { self.add_values([index], [delta], self.starts.len()) };
        }

        /// Hints the cache for a future access; index need not be in bounds.
        pub fn prefetch(&self, index: usize) {
            #[cfg(target_arch = "x86_64")]
            {
                if index <= self.len {
                    let mut index = index;
                    for &address in self.starts.iter().take(2) {
                        index /= K::B;
                        // SAFETY: a boundary at the end uses the first block of the next level.
                        unsafe {
                            prefetch_block(&*self.blocks.as_ptr().with_addr(address).add(index));
                        }
                    }
                }
            }
            let _ = index;
        }

        fn build_level(
            len: usize,
            mut values: impl Iterator<Item = K::Value>,
            blocks: &mut Vec<K::Block>,
            offsets: &mut Vec<usize>,
        ) -> Vec<K::Value> {
            offsets.push(blocks.len() * size_of::<K::Block>());
            let count = len / K::B;
            let totals = (0..count).map(|_| {
                let block = K::block(values.by_ref().take(K::B - 1));
                // SAFETY: the portable kernel accepts ends below B.
                let prefix = unsafe { K::prefix::<0>(&block, K::B - 1) };
                blocks.push(block);
                K::combine(prefix, values.next().unwrap())
            });
            let (root, upper) = if count < K::B {
                (Some(K::block(totals)), Vec::new())
            } else {
                (None, totals.collect())
            };
            // Only the leaves can share the next block's prefix(0) at a full boundary.
            // A partial child may still send updates to the last block of an upper level.
            if offsets.len() > 1 || !len.is_multiple_of(K::B) {
                blocks.push(K::block(values.take(len % K::B)));
            }
            if let Some(root) = root {
                offsets.push(blocks.len() * size_of::<K::Block>());
                blocks.push(root);
            }
            upper
        }

        /// # Safety
        /// All indices must be below len and depth at most the number of levels.
        unsafe fn add_values<const N: usize>(
            &mut self,
            indices: [usize; N],
            values: [K::Value; N],
            depth: usize,
        ) {
            // With AVX2 enabled at the call site the loop can be inlined there.
            // Otherwise enter the selected feature once for the entire loop.
            // SAFETY: the caller bounds the indices and construction selects a supported backend.
            unsafe {
                match self.backend {
                    SimdBackend::Scalar => self.add::<0, N>(indices, values, depth),
                    SimdBackend::Avx2 if cfg!(target_feature = "avx2") => {
                        self.add::<1, N>(indices, values, depth)
                    }
                    SimdBackend::Avx512 if cfg!(target_feature = "avx2") => {
                        self.add::<2, N>(indices, values, depth)
                    }
                    SimdBackend::Avx2 => self.add_avx2(indices, values, depth),
                    SimdBackend::Avx512 => self.add_avx512(indices, values, depth),
                }
            }
        }

        /// # Safety
        /// All indices must be below len and depth at most the number of levels.
        #[cfg_attr(target_arch = "x86_64", target_feature(enable = "avx2"))]
        unsafe fn add_avx2<const N: usize>(
            &mut self,
            indices: [usize; N],
            values: [K::Value; N],
            depth: usize,
        ) {
            // SAFETY: the caller bounds the updates and the backend guarantees AVX2.
            unsafe { self.add::<1, N>(indices, values, depth) };
        }

        /// # Safety
        /// All indices must be below len and depth at most the number of levels.
        #[cfg_attr(
            target_arch = "x86_64",
            target_feature(enable = "avx512f,avx512dq,avx512cd,avx512bw,avx512vl")
        )]
        unsafe fn add_avx512<const N: usize>(
            &mut self,
            indices: [usize; N],
            values: [K::Value; N],
            depth: usize,
        ) {
            // SAFETY: the caller bounds the updates and the backend guarantees AVX-512.
            unsafe { self.add::<2, N>(indices, values, depth) };
        }

        /// # Safety
        /// The indices and depth must be in bounds, and the CPU must support ISA.
        #[inline(always)]
        unsafe fn add<const ISA: u8, const N: usize>(
            &mut self,
            mut indices: [usize; N],
            values: [K::Value; N],
            depth: usize,
        ) {
            // SAFETY: the addresses point to the starts of the levels, and each checked
            // index selects a real block in each of the first depth levels.
            unsafe {
                for &address in self.starts.get_unchecked(..depth) {
                    for (index, value) in indices.iter_mut().zip(values) {
                        let block = self
                            .blocks
                            .as_mut_ptr()
                            .with_addr(address)
                            .add(*index / K::B);
                        K::add::<ISA>(&mut *block, *index % K::B, value);
                        *index /= K::B;
                    }
                }
            }
        }
        /// # Safety
        /// The index must be below len.
        unsafe fn point_value(&self, index: usize) -> K::Value
        where
            K: SimdFenwickGroup,
        {
            // SAFETY: the caller bounds the index and construction selects a supported backend.
            unsafe {
                match self.backend {
                    SimdBackend::Scalar => self.point::<0>(index),
                    SimdBackend::Avx2 => self.point::<1>(index),
                    SimdBackend::Avx512 => self.point::<2>(index),
                }
            }
        }

        /// # Safety
        /// The index must be below len, and the CPU must support ISA.
        unsafe fn point<const ISA: u8>(&self, mut index: usize) -> K::Value
        where
            K: SimdFenwickGroup,
        {
            let mut before = K::unit();
            // SAFETY: each level contains the block of the current index. Only
            // a full block's last lane needs its total from the parent.
            unsafe {
                for &address in self.starts.iter() {
                    let block = &*self.blocks.as_ptr().with_addr(address).add(index / K::B);
                    let lane = index % K::B;
                    before = K::combine(before, K::prefix::<ISA>(block, lane));
                    if lane + 1 != K::B {
                        return K::combine(K::inverse(before), K::prefix::<ISA>(block, lane + 1));
                    }
                    index /= K::B;
                }
            }
            unreachable!()
        }

        /// # Safety
        /// All endpoints must be at most len.
        unsafe fn prefixes<const N: usize>(&self, ends: [usize; N]) -> [K::Value; N] {
            // SAFETY: the caller bounds the endpoints and construction selects a supported backend.
            unsafe {
                match self.backend {
                    SimdBackend::Scalar => self.prefixes_with::<0, N>(ends),
                    SimdBackend::Avx2 => self.prefixes_with::<1, N>(ends),
                    SimdBackend::Avx512 => self.prefixes_with::<2, N>(ends),
                }
            }
        }

        /// # Safety
        /// The endpoints must be at most len, and the CPU must support ISA.
        unsafe fn prefixes_with<const ISA: u8, const N: usize>(
            &self,
            ends: [usize; N],
        ) -> [K::Value; N] {
            // SAFETY: the caller bounds the endpoints and guarantees ISA.
            unsafe {
                match self.starts.len() {
                    1 => self.prefixes_depth::<ISA, N, 1>(ends),
                    2 => self.prefixes_depth::<ISA, N, 2>(ends),
                    3 => self.prefixes_depth::<ISA, N, 3>(ends),
                    4 => self.prefixes_depth::<ISA, N, 4>(ends),
                    5 => self.prefixes_depth::<ISA, N, 5>(ends),
                    6 => self.prefixes_depth::<ISA, N, 6>(ends),
                    7 => self.prefixes_depth::<ISA, N, 7>(ends),
                    8 => self.prefixes_depth::<ISA, N, 8>(ends),
                    _ => self.prefixes_depth::<ISA, N, 0>(ends),
                }
            }
        }

        /// # Safety
        /// The endpoints and D must be in bounds, and the CPU must support ISA.
        unsafe fn prefixes_depth<const ISA: u8, const N: usize, const D: usize>(
            &self,
            ends: [usize; N],
        ) -> [K::Value; N] {
            let mut values = [K::unit(); N];
            let depth = if D == 0 { self.starts.len() } else { D };
            // SAFETY: endpoints at a full boundary use prefix(0) of the next level.
            // All other endpoints select a block in this level. The caller guarantees ISA.
            unsafe {
                for at in 0..depth {
                    let level = self
                        .blocks
                        .as_ptr()
                        .with_addr(*self.starts.get_unchecked(at));
                    for (value, &end) in values.iter_mut().zip(&ends) {
                        let i = end >> (at * K::B.trailing_zeros() as usize);
                        *value =
                            K::combine(*value, K::prefix::<ISA>(&*level.add(i / K::B), i % K::B));
                    }
                }
            }
            values
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use crate::{
            data_structure::{SimdAddI32, SimdAddI64},
            tools::Xorshift,
        };
        use std::num::Wrapping;

        #[test]
        fn test_fenwick() {
            let mut rng = Xorshift::default();
            let backends = vec![SimdBackend::Scalar];
            #[cfg(target_arch = "x86_64")]
            let backends = {
                let mut backends = backends;
                if is_x86_feature_detected!("avx2") {
                    backends.push(SimdBackend::Avx2);
                }
                if crate::tools::avx512_supported() {
                    backends.push(SimdBackend::Avx512);
                }
                backends
            };
            macro_rules! check {
                ($kernel:ty, $value:ty) => {
                    for len in [
                        0, 1, 2, 7, 8, 9, 15, 16, 17, 63, 64, 65, 255, 256, 257, 1023, 1024, 1025,
                        4095, 4096, 4097,
                    ] {
                        let initial: Vec<_> = (0..len).map(|_| rng.rand64() as $value).collect();
                        for &backend in &backends {
                            let mut bit = SimdBinaryIndexedTree::<$kernel>::from_keys(
                                initial.iter().copied().map(Wrapping),
                            );
                            bit.backend = backend;
                            let mut expected = initial.clone();
                            if len != 0 {
                                let prefix = |i: usize| {
                                    initial[..=i]
                                        .iter()
                                        .copied()
                                        .fold(0, <$value>::wrapping_add)
                                };
                                let indices = [len / 2, len - 1, 0];
                                assert_eq!(
                                    bit.accumulate_values(indices).map(|x| x.0),
                                    indices.map(prefix)
                                );
                            }
                            for end in 0..=len {
                                assert_eq!(
                                    bit.accumulate0(end).0,
                                    expected[..end]
                                        .iter()
                                        .copied()
                                        .fold(0, <$value>::wrapping_add)
                                );
                            }
                            for step in 0..1000 {
                                if len != 0 {
                                    let width = <$kernel as SimdFenwickKernel>::B;
                                    let index = match step % 8 {
                                        0 => 0,
                                        1 => len - 1,
                                        2 => (width - 1).min(len - 1),
                                        3 => width.min(len - 1),
                                        4 => len / 2,
                                        _ => rng.rand(len as u64) as usize,
                                    };
                                    let value = match step % 7 {
                                        0 => <$value>::MIN,
                                        1 => <$value>::MAX,
                                        2 => 0,
                                        _ => rng.rand64() as $value,
                                    };
                                    if step % 3 == 0 {
                                        let other = match step % 5 {
                                            0 => index,
                                            1 => len - 1,
                                            2 => 0,
                                            _ => rng.rand(len as u64) as usize,
                                        };
                                        bit.update_inverse_pair(index, other, Wrapping(value));
                                        expected[index] = expected[index].wrapping_add(value);
                                        expected[other] = expected[other].wrapping_sub(value);
                                        assert_eq!(bit.get(other).0, expected[other]);
                                    } else if rng.rand(2) == 0 {
                                        bit.update(index, Wrapping(value));
                                        expected[index] = expected[index].wrapping_add(value);
                                    } else {
                                        bit.set(index, Wrapping(value));
                                        expected[index] = value;
                                    }
                                    assert_eq!(bit.get(index).0, expected[index]);
                                }
                                let (left, right) = match step % 11 {
                                    0 => (0, len),
                                    1 => (len, len),
                                    _ => {
                                        let left = rng.rand(len as u64 + 1) as usize;
                                        let right =
                                            left + rng.rand((len - left + 1) as u64) as usize;
                                        (left, right)
                                    }
                                };
                                assert_eq!(
                                    bit.fold(left, right).0,
                                    expected[left..right]
                                        .iter()
                                        .copied()
                                        .fold(0, <$value>::wrapping_add)
                                );
                            }
                        }
                    }
                };
            }
            check!(SimdAddI32, i32);
            check!(SimdAddI64, i64);
        }
        #[test]
        fn test_custom_kernel() {
            struct Sum<const B: usize>;
            impl<const B: usize> SimdFenwickKernel for Sum<B> {
                const B: usize = B;
                type Key = u32;
                type Output = u32;
                type Value = u32;
                type Block = [u32; B];
                fn unit() -> u32 {
                    0
                }
                fn encode(key: u32) -> u32 {
                    key
                }
                fn decode(value: u32) -> u32 {
                    value
                }
                fn combine(left: u32, right: u32) -> u32 {
                    left.wrapping_add(right)
                }
                fn block(values: impl Iterator<Item = u32>) -> Self::Block {
                    let mut block = [0; B];
                    for (lane, value) in values.enumerate() {
                        // SAFETY: the portable kernel supports every input lane.
                        unsafe { Self::add::<0>(&mut block, lane, value) };
                    }
                    block
                }
                unsafe fn add<const ISA: u8>(block: &mut Self::Block, mut lane: usize, value: u32) {
                    while lane < B {
                        block[lane] = block[lane].wrapping_add(value);
                        lane |= lane + 1;
                    }
                }
                unsafe fn prefix<const ISA: u8>(block: &Self::Block, mut end: usize) -> u32 {
                    let mut value = 0;
                    while end != 0 {
                        value = block[end - 1].wrapping_add(value);
                        end &= end - 1;
                    }
                    value
                }
            }
            impl<const B: usize> SimdFenwickGroup for Sum<B> {
                fn inverse(value: u32) -> u32 {
                    value.wrapping_neg()
                }
            }
            fn check<const B: usize>() {
                let mut rng = Xorshift::default();
                let sum = |values: &[u32]| values.iter().copied().fold(0, u32::wrapping_add);
                for len in [0, 1, B - 1, B, B + 1, B * B - 1, B * B, B * B + 1, 1025] {
                    for from_keys in [false, true] {
                        let mut values = vec![0; len];
                        let mut bit = if from_keys {
                            values.fill_with(|| rng.rand64() as u32);
                            SimdBinaryIndexedTree::<Sum<B>>::from_keys(values.iter().copied())
                        } else {
                            SimdBinaryIndexedTree::<Sum<B>>::new(len)
                        };
                        bit.prefetch(usize::MAX);
                        for end in 0..=len {
                            assert_eq!(bit.accumulate0(end), sum(&values[..end]));
                        }
                        for step in 0..1000 {
                            if len != 0 {
                                let index = match step % 5 {
                                    0 => 0,
                                    1 => len - 1,
                                    2 => (B - 1).min(len - 1),
                                    _ => rng.rand(len as u64) as usize,
                                };
                                let value = rng.rand64() as u32;
                                match step % 3 {
                                    0 => {
                                        bit.update(index, value);
                                        values[index] = values[index].wrapping_add(value);
                                    }
                                    1 => {
                                        bit.set(index, value);
                                        values[index] = value;
                                    }
                                    _ => {
                                        let other = rng.rand(len as u64) as usize;
                                        bit.update_inverse_pair(index, other, value);
                                        values[index] = values[index].wrapping_add(value);
                                        values[other] = values[other].wrapping_sub(value);
                                    }
                                }
                                assert_eq!(bit.get(index), values[index]);
                            }
                            let (left, right) = match step % 4 {
                                0 => (0, len),
                                1 => (len, len),
                                _ => {
                                    let left = rng.rand(len as u64 + 1) as usize;
                                    (left, left + rng.rand((len - left + 1) as u64) as usize)
                                }
                            };
                            assert_eq!(bit.accumulate0(right), sum(&values[..right]));
                            assert_eq!(bit.fold(left, right), sum(&values[left..right]));
                            if step % 127 == 0 {
                                bit = bit.clone();
                            }
                        }
                    }
                }
            }
            check::<2>();
            check::<4>();
            check::<16>();
            check::<64>();
        }
    }
}

#[codesnip::entry("_SimdFenwickAdapter", when("SimdMonoid", "SimdBinaryIndexedTree"))]
mod fenwick_monoid {
    use super::{Commutative, Invertible, SimdMonoid, simd_monoid::LANES};
    use super::{SimdFenwickGroup, SimdFenwickKernel};

    #[repr(align(64))]
    #[derive(Clone, Debug)]
    pub struct FenwickBlock<T>([T; LANES]);

    impl<M> SimdFenwickKernel for M
    where
        M: SimdMonoid + Commutative,
    {
        const B: usize = LANES;
        type Key = M::T;
        type Output = M::T;
        type Value = M::T;
        type Block = FenwickBlock<M::T>;

        fn unit() -> M::T {
            M::unit()
        }
        fn encode(key: M::T) -> M::T {
            key
        }
        fn decode(value: M::T) -> M::T {
            value
        }
        fn combine(left: M::T, right: M::T) -> M::T {
            M::operate(&left, &right)
        }
        #[inline(always)]
        fn block(values: impl Iterator<Item = M::T>) -> Self::Block {
            let mut block = [M::unit(); LANES];
            for (i, value) in values.enumerate() {
                block[i + 1] = M::operate(&block[i], &value);
            }
            FenwickBlock(block)
        }
        // Without AVX2 in the build, the update loop of each ISA must inline this call.
        // With it, the hint makes additions slower.
        #[cfg_attr(all(target_arch = "x86_64", not(target_feature = "avx2")), inline)]
        unsafe fn add<const ISA: u8>(block: &mut Self::Block, lane: usize, value: M::T) {
            // SAFETY: the kernel contract guarantees ISA and lane < LANES.
            unsafe { M::broadcast_suffix::<ISA>(&mut block.0, lane + 1, value) };
        }
        unsafe fn prefix<const ISA: u8>(block: &Self::Block, end: usize) -> M::T {
            block.0[end]
        }
    }

    impl<M> SimdFenwickGroup for M
    where
        M: SimdMonoid + Commutative + Invertible,
    {
        fn inverse(value: M::T) -> M::T {
            M::inverse(&value)
        }
    }
}
