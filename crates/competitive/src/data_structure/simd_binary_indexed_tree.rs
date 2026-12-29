#[cfg(target_arch = "x86_64")]
use super::prefetch_block;
#[cfg(target_arch = "x86_64")]
use super::simd;
use super::{Commutative, DaryAddKernelI32, DaryAddKernelI64, Invertible, SimdMonoid, simd_monoid};
use super::{SimdBackend, simd_backend};

#[codesnip::entry("SimdBinaryIndexedTree")]
pub use self::simd_fenwick_tree::{SimdBinaryIndexedTree, SimdFenwickGroup, SimdFenwickKernel};

#[codesnip::entry("SimdBinaryIndexedTree", include("avx_helper"))]
mod simd_fenwick_tree {
    #[cfg(target_arch = "x86_64")]
    use super::prefetch_block;
    use super::{SimdBackend, simd_backend};
    use std::fmt::{self, Debug, Formatter};

    /// Block operations for a binary indexed tree over a commutative monoid.
    ///
    /// B is a power of two greater than one. The sum of each full block is a value
    /// at the next level. `block` receives the values except the last one of a full
    /// block. `add` adds to the value at lane, which may be that last one.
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
        fn block(values: &[Self::Value]) -> Self::Block;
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

    pub struct SimdBinaryIndexedTree<K>
    where
        K: SimdFenwickKernel,
    {
        levels: Vec<Vec<K::Block>>,
        len: usize,
        backend: SimdBackend,
    }
    impl<K> Clone for SimdBinaryIndexedTree<K>
    where
        K: SimdFenwickKernel<Block: Clone>,
    {
        fn clone(&self) -> Self {
            Self {
                levels: self.levels.clone(),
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
                .field("levels", &self.levels)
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
            let mut values: Vec<_> = values.collect();
            let len = values.len();
            let mut levels = Vec::new();
            while !values.is_empty() {
                let mut chunks = values.chunks_exact(K::B);
                let mut blocks = Vec::with_capacity(chunks.len() + 1);
                let mut upper = Vec::with_capacity(chunks.len());
                for chunk in &mut chunks {
                    let block = K::block(&chunk[..K::B - 1]);
                    // SAFETY: the portable kernel accepts ends below B.
                    let prefix = unsafe { K::prefix::<0>(&block, K::B - 1) };
                    upper.push(K::combine(prefix, chunk[K::B - 1]));
                    blocks.push(block);
                }
                // A multiple of B still needs a sentinel block at the end.
                blocks.push(K::block(chunks.remainder()));
                levels.push(blocks);
                values = upper;
            }
            Self {
                levels,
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
            unsafe { self.add_value(index, value) };
        }
        pub fn accumulate0(&self, end: usize) -> K::Output {
            assert!(end <= self.len);
            // SAFETY: the assertion bounds the endpoint.
            K::decode(unsafe { self.prefixes([end], self.levels.len())[0] })
        }
        pub fn accumulate(&self, index: usize) -> K::Output {
            assert!(index < self.len);
            self.accumulate0(index + 1)
        }
        /// Inclusive prefixes at several indices, in the kernel representation.
        pub fn accumulate_values<const N: usize>(&self, indices: [usize; N]) -> [K::Value; N] {
            assert!(indices.iter().all(|&i| i < self.len));
            // SAFETY: all inclusive indices are in bounds.
            unsafe { self.prefixes(indices.map(|i| i + 1), self.levels.len()) }
        }
        pub fn fold(&self, left: usize, right: usize) -> K::Output
        where
            K: SimdFenwickGroup,
        {
            assert!(left <= right && right <= self.len);
            // SAFETY: the assertion bounds both endpoints and checks their order.
            K::decode(unsafe { self.fold_value::<false>(left, right) })
        }
        pub fn get(&self, index: usize) -> K::Output
        where
            K: SimdFenwickGroup,
        {
            assert!(index < self.len);
            // SAFETY: the assertion bounds the one-element range.
            K::decode(unsafe { self.fold_value::<true>(index, index + 1) })
        }
        pub fn set(&mut self, index: usize, value: K::Key)
        where
            K: SimdFenwickGroup,
        {
            assert!(index < self.len);
            // SAFETY: the assertion bounds the one-element range.
            let old = unsafe { self.fold_value::<true>(index, index + 1) };
            let delta = K::combine(K::inverse(old), K::encode(value));
            // SAFETY: the assertion checks the index.
            unsafe { self.add_value(index, delta) };
        }

        /// Hints the cache for a future access; index need not be in bounds.
        pub fn prefetch(&self, index: usize) {
            #[cfg(target_arch = "x86_64")]
            {
                let mut index = index;
                for level in self.levels.iter().take(2) {
                    if let Some(block) = level.get(index / K::B) {
                        prefetch_block(block);
                    }
                    index /= K::B;
                }
            }
            let _ = index;
        }

        /// # Safety
        /// `index < self.len`.
        unsafe fn add_value(&mut self, index: usize, value: K::Value) {
            // SAFETY: the caller bounds the index, and construction selects a supported backend.
            unsafe {
                match self.backend {
                    SimdBackend::Scalar => self.add::<0>(index, value),
                    SimdBackend::Avx2 => self.add::<1>(index, value),
                    SimdBackend::Avx512 => self.add::<2>(index, value),
                }
            }
        }

        unsafe fn add<const ISA: u8>(&mut self, mut index: usize, value: K::Value) {
            // SAFETY: the checked index maps to a real cell at every level, and ISA is supported.
            unsafe {
                for level in &mut self.levels {
                    K::add::<ISA>(level.get_unchecked_mut(index / K::B), index % K::B, value);
                    index /= K::B;
                }
            }
        }
        /// # Safety
        /// `left <= right <= self.len`. For `POINT`, the range contains exactly one element.
        unsafe fn fold_value<const POINT: bool>(&self, left: usize, right: usize) -> K::Value
        where
            K: SimdFenwickGroup,
        {
            if left == right {
                return K::unit();
            }
            // Point access cancels the shared ancestors; range folds keep a predictable depth.
            let depth = if POINT {
                ((left ^ right).ilog2() / K::B.trailing_zeros() + 1) as usize
            } else {
                self.levels.len()
            };
            // SAFETY: depth ranges over existing levels and the caller bounds both endpoints.
            let [l, r] = unsafe { self.prefixes([left, right], depth) };
            K::combine(K::inverse(l), r)
        }

        /// # Safety
        /// All endpoints must be at most len and depth at most the number of levels.
        unsafe fn prefixes<const N: usize>(&self, ends: [usize; N], depth: usize) -> [K::Value; N] {
            // SAFETY: the caller bounds the endpoints and construction selects a supported backend.
            unsafe {
                match self.backend {
                    SimdBackend::Scalar => self.prefixes_with::<0, N>(ends, depth),
                    SimdBackend::Avx2 => self.prefixes_with::<1, N>(ends, depth),
                    SimdBackend::Avx512 => self.prefixes_with::<2, N>(ends, depth),
                }
            }
        }

        unsafe fn prefixes_with<const ISA: u8, const N: usize>(
            &self,
            ends: [usize; N],
            depth: usize,
        ) -> [K::Value; N] {
            // SAFETY: the caller guarantees the depth, endpoints and ISA.
            unsafe {
                match depth {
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

        unsafe fn prefixes_depth<const ISA: u8, const N: usize, const D: usize>(
            &self,
            ends: [usize; N],
        ) -> [K::Value; N] {
            let mut values = [K::unit(); N];
            let depth = if D == 0 { self.levels.len() } else { D };
            // SAFETY: depth and endpoints are in bounds, including sentinel blocks, and ISA is supported.
            unsafe {
                for at in 0..depth {
                    let level = self.levels.get_unchecked(at);
                    for (value, &end) in values.iter_mut().zip(&ends) {
                        let i = end >> (at * K::B.trailing_zeros() as usize);
                        *value = K::combine(
                            *value,
                            K::prefix::<ISA>(level.get_unchecked(i / K::B), i % K::B),
                        );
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
            data_structure::{DaryAddKernelI32, DaryAddKernelI64},
            tools::Xorshift,
        };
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
                                initial.iter().copied(),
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
                                assert_eq!(bit.accumulate_values(indices), indices.map(prefix));
                            }
                            for end in 0..=len {
                                assert_eq!(
                                    bit.accumulate0(end),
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
                                    if rng.rand(2) == 0 {
                                        bit.update(index, value);
                                        expected[index] = expected[index].wrapping_add(value);
                                    } else {
                                        bit.set(index, value);
                                        expected[index] = value;
                                    }
                                    assert_eq!(bit.get(index), expected[index]);
                                }
                                let left = rng.rand(len as u64 + 1) as usize;
                                let right = left + rng.rand((len - left + 1) as u64) as usize;
                                assert_eq!(
                                    bit.fold(left, right),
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
            check!(DaryAddKernelI32, i32);
            check!(DaryAddKernelI64, i64);
        }
        #[test]
        fn test_commutative_monoid() {
            struct Minimum<const B: usize>;
            impl<const B: usize> SimdFenwickKernel for Minimum<B> {
                const B: usize = B;
                type Key = u32;
                type Output = u32;
                type Value = u32;
                type Block = [u32; B];
                fn unit() -> u32 {
                    u32::MAX
                }
                fn encode(key: u32) -> u32 {
                    key
                }
                fn decode(value: u32) -> u32 {
                    value
                }
                fn combine(left: u32, right: u32) -> u32 {
                    left.min(right)
                }
                fn block(values: &[u32]) -> Self::Block {
                    let mut block = [u32::MAX; B];
                    for (lane, &value) in values.iter().enumerate() {
                        // SAFETY: the portable kernel supports every input lane.
                        unsafe { Self::add::<0>(&mut block, lane, value) };
                    }
                    block
                }
                unsafe fn add<const ISA: u8>(block: &mut Self::Block, mut lane: usize, value: u32) {
                    while lane < B {
                        block[lane] = block[lane].min(value);
                        lane |= lane + 1;
                    }
                }
                unsafe fn prefix<const ISA: u8>(block: &Self::Block, mut end: usize) -> u32 {
                    let mut value = u32::MAX;
                    while end != 0 {
                        value = value.min(block[end - 1]);
                        end &= end - 1;
                    }
                    value
                }
            }
            fn check<const B: usize>() {
                let mut rng = Xorshift::default();
                for len in [0, 1, B - 1, B, B + 1, B * B - 1, B * B, B * B + 1, 1025] {
                    for from_keys in [false, true] {
                        let mut values: Vec<_> = (0..len)
                            .map(|_| {
                                if from_keys {
                                    rng.rand64() as u32
                                } else {
                                    u32::MAX
                                }
                            })
                            .collect();
                        let mut bit = if from_keys {
                            SimdBinaryIndexedTree::<Minimum<B>>::from_keys(values.iter().copied())
                        } else {
                            SimdBinaryIndexedTree::<Minimum<B>>::new(len)
                        };
                        for end in 0..=len {
                            assert_eq!(
                                bit.accumulate0(end),
                                values[..end].iter().copied().min().unwrap_or(u32::MAX)
                            );
                        }
                        for step in 0..1000 {
                            if len != 0 {
                                let index = match step % 5 {
                                    0 => 0,
                                    1 => len - 1,
                                    2 => (B - 1).min(len - 1),
                                    _ => rng.rand(len as u64) as usize,
                                };
                                let value = if step == 999 { 0 } else { rng.rand64() as u32 };
                                bit.update(index, value);
                                values[index] = values[index].min(value);
                            }
                            let end = match step % 4 {
                                0 => 0,
                                1 => len,
                                _ => rng.rand(len as u64 + 1) as usize,
                            };
                            assert_eq!(
                                bit.accumulate0(end),
                                values[..end].iter().copied().min().unwrap_or(u32::MAX)
                            );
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

    impl<M> SimdFenwickKernel for M
    where
        M: SimdMonoid + Commutative,
    {
        const B: usize = LANES;
        type Key = M::T;
        type Output = M::T;
        type Value = M::T;
        type Block = [M::T; LANES];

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
        fn block(values: &[M::T]) -> Self::Block {
            let mut block = [M::unit(); LANES];
            for (i, value) in values.iter().enumerate() {
                block[i + 1] = M::operate(&block[i], value);
            }
            block
        }
        unsafe fn add<const ISA: u8>(block: &mut Self::Block, lane: usize, value: M::T) {
            unsafe { M::broadcast_suffix::<ISA>(block, lane + 1, value) };
        }
        unsafe fn prefix<const ISA: u8>(block: &Self::Block, end: usize) -> M::T {
            block[end]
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

#[codesnip::entry(
    "_DaryFenwickKernel",
    when("DaryAddKernel", "SimdBinaryIndexedTree"),
    include("_simd")
)]
mod fenwick_numeric {
    #[cfg(target_arch = "x86_64")]
    use super::simd;
    use super::{DaryAddKernelI32, DaryAddKernelI64};
    use super::{SimdFenwickGroup, SimdFenwickKernel};

    #[repr(C, align(64))]
    #[derive(Clone, Debug)]
    pub struct FenwickNumericBlock<T, const B: usize>([T; B]);

    macro_rules! define_fenwick_kernel {
        ($kernel:ty, $value:ty, $branch:expr, $unsigned:ty, $avx2:ident, $avx512:ident) => {
            impl SimdFenwickKernel for $kernel {
                const B: usize = $branch;
                type Key = $value;
                type Output = $value;
                type Value = $value;
                type Block = FenwickNumericBlock<$value, $branch>;
                fn unit() -> $value {
                    0
                }
                fn encode(key: $value) -> $value {
                    key
                }
                fn decode(value: $value) -> $value {
                    value
                }
                fn combine(left: $value, right: $value) -> $value {
                    left.wrapping_add(right)
                }
                fn block(values: &[$value]) -> Self::Block {
                    let mut block = [0; $branch];
                    // The last Fenwick cell lives one level up. Use its spare
                    // lane for the empty prefix so all queries are direct loads.
                    for (i, &value) in values.iter().enumerate() {
                        block[i + 1] = value.wrapping_add(block[i]);
                    }
                    FenwickNumericBlock(block)
                }
                unsafe fn add<const ISA: u8>(
                    block: &mut Self::Block,
                    mut lane: usize,
                    value: $value,
                ) {
                    lane += 1;
                    #[cfg(target_arch = "x86_64")]
                    if ISA != 0 {
                        // SAFETY: signed and unsigned arrays have the same layout and the caller guarantees ISA.
                        unsafe {
                            let values = &mut *block.0.as_mut_ptr().cast::<[$unsigned; $branch]>();
                            if ISA == 1 {
                                simd::$avx2(values, lane, value as $unsigned);
                            } else {
                                simd::$avx512(values, lane, value as $unsigned);
                            }
                        }
                        return;
                    }
                    while lane < $branch {
                        block.0[lane] = block.0[lane].wrapping_add(value);
                        lane += 1;
                    }
                }
                unsafe fn prefix<const ISA: u8>(block: &Self::Block, end: usize) -> $value {
                    block.0[end]
                }
            }
            impl SimdFenwickGroup for $kernel {
                fn inverse(value: $value) -> $value {
                    value.wrapping_neg()
                }
            }
        };
    }
    define_fenwick_kernel!(
        DaryAddKernelI32,
        i32,
        16,
        u32,
        add_suffix_u32x16_avx2,
        add_suffix_u32x16_avx512
    );
    define_fenwick_kernel!(
        DaryAddKernelI64,
        i64,
        16,
        u64,
        add_suffix_u64x16_avx2,
        add_suffix_u64x16_avx512
    );
}
