#[cfg(target_arch = "x86_64")]
use super::simd;
use super::{SimdBackend, simd_backend};

#[repr(C, align(64))]
#[derive(Clone, Debug)]
struct HeapBlock<T, const D: usize>([T; D]);

impl<T: Copy, const D: usize> HeapBlock<T, D> {
    #[inline(always)]
    fn filled(value: T) -> Self {
        Self([value; D])
    }

    /// # Safety
    /// `index < D`.
    #[inline(always)]
    unsafe fn get(&self, index: usize) -> T {
        // SAFETY: the caller bounds the lane.
        unsafe { *self.0.get_unchecked(index) }
    }

    /// # Safety
    /// `index < D`.
    #[inline(always)]
    unsafe fn set(&mut self, index: usize, value: T) {
        // SAFETY: the caller bounds the lane.
        unsafe {
            *self.0.get_unchecked_mut(index) = value;
        }
    }
}

#[repr(C, align(64))]
#[derive(Clone, Debug)]
struct U128HeapBlock {
    low: [u64; 4],
    high: [u64; 4],
}

impl U128HeapBlock {
    #[inline(always)]
    fn filled(value: u128) -> Self {
        Self {
            low: [value as u64; 4],
            high: [(value >> 64) as u64; 4],
        }
    }

    /// # Safety
    /// `index < 4`.
    #[inline(always)]
    unsafe fn get(&self, index: usize) -> u128 {
        // SAFETY: the caller bounds the lane in both arrays.
        unsafe {
            (*self.high.get_unchecked(index) as u128) << 64 | *self.low.get_unchecked(index) as u128
        }
    }

    /// # Safety
    /// `index < 4`.
    #[inline(always)]
    unsafe fn set(&mut self, index: usize, value: u128) {
        // SAFETY: the caller bounds the lane in both arrays.
        unsafe {
            *self.low.get_unchecked_mut(index) = value as u64;
            *self.high.get_unchecked_mut(index) = (value >> 64) as u64;
        }
    }
}

#[inline(always)]
fn max_index<T: Copy + Ord, const D: usize>(values: &[T; D]) -> usize {
    // Track the value separately to avoid dependent array loads.
    let mut maximum = values[0];
    let mut result = 0;
    for (index, &value) in values.iter().enumerate().skip(1) {
        if value > maximum {
            maximum = value;
            result = index;
        }
    }
    result
}

#[inline(always)]
fn max_index_u128(values: &U128HeapBlock) -> usize {
    let mut result = 0;
    for index in 1..4 {
        if values.high[index] > values.high[result]
            || (values.high[index] == values.high[result] && values.low[index] > values.low[result])
        {
            result = index;
        }
    }
    result
}

macro_rules! define_dary_heap {
    (
        $name:ident,
        $doc:literal,
        $value:ty,
        $storage:ty,
        $branch:expr,
        $block:ty
        , encode = $encode:expr
        , decode = $decode:expr
        $(, $field:ident: $field_type:ty = $field_value:expr)*
        $(,)?
    ) => {
        #[doc = $doc]
        #[derive(Clone, Debug)]
        pub struct $name {
            root: $storage,
            blocks: Vec<$block>,
            len: usize,
            $(#[cfg(target_arch = "x86_64")] $field: $field_type,)*
        }

        impl $name {
            pub fn new() -> Self {
                Self::with_capacity(0)
            }

            pub fn with_capacity(capacity: usize) -> Self {
                Self::empty(capacity $(, $field_value)*)
            }

            #[inline]
            pub fn len(&self) -> usize {
                self.len
            }

            #[inline]
            pub fn is_empty(&self) -> bool {
                self.len == 0
            }

            #[inline]
            pub fn peek(&self) -> Option<$value> {
                (self.len != 0).then(|| Self::decode(self.root))
            }

            pub fn push(&mut self, value: $value) {
                let value = Self::encode(value);
                if self.len == 0 {
                    self.root = value;
                    self.len = 1;
                    return;
                }
                let mut hole = self.len;
                let block = (hole - 1) / $branch;
                if block == self.blocks.len() {
                    self.blocks.push(<$block>::filled(<$storage>::MIN));
                }
                self.len += 1;
                while hole != 0 {
                    let parent = (hole - 1) / $branch;
                    // SAFETY: the parent precedes the occupied hole.
                    let parent_key = unsafe { self.key(parent) };
                    if parent_key >= value {
                        break;
                    }
                    // SAFETY: the new slot was allocated before increasing len, and later
                    // holes are its ancestors.
                    unsafe { self.set_key(hole, parent_key) };
                    hole = parent;
                }
                // SAFETY: the final hole is the new slot or an occupied ancestor.
                unsafe { self.set_key(hole, value) };
            }

            pub fn pop(&mut self) -> Option<$value> {
                if self.len == 0 {
                    return None;
                }
                let result = self.root;
                if self.len == 1 {
                    self.root = <$storage>::MIN;
                    self.len = 0;
                    return Some(Self::decode(result));
                }
                let last = self.len - 1;
                // SAFETY: last is still within the heap.
                let value = unsafe { self.key(last) };
                // SAFETY: last is still within the heap.
                unsafe { self.set_key(last, <$storage>::MIN) };
                self.len = last;
                // SAFETY: at least the root remains after the removal.
                unsafe { self.sift_down(0, value) };
                Some(Self::decode(result))
            }

            /// Unconditionally replaces the greatest value, or inserts into an empty heap.
            pub fn replace(&mut self, value: $value) -> Option<$value> {
                if self.len == 0 {
                    self.push(value);
                    return None;
                }
                let result = self.root;
                // SAFETY: the empty case returned above, so the root is occupied.
                unsafe { self.sift_down(0, Self::encode(value)) };
                Some(Self::decode(result))
            }

            pub fn clear(&mut self) {
                self.root = <$storage>::MIN;
                self.blocks.clear();
                self.len = 0;
            }

            pub fn into_sorted_vec(mut self) -> Vec<$value> {
                let mut values = Vec::with_capacity(self.len);
                while let Some(value) = self.pop() {
                    values.push(value);
                }
                values.reverse();
                values
            }

            fn empty(capacity: usize $(, $field: $field_type)*) -> Self {
                $({ let _ = &$field; })*
                Self {
                    root: <$storage>::MIN,
                    blocks: Vec::with_capacity(capacity.saturating_sub(1).div_ceil($branch)),
                    len: 0,
                    $(#[cfg(target_arch = "x86_64")] $field,)*
                }
            }

            fn build(values: Vec<$value> $(, $field: $field_type)*) -> Self {
                let len = values.len();
                let mut heap = Self::empty(len $(, $field)*);
                heap.len = len;
                if let Some((&root, values)) = values.split_first() {
                    heap.root = Self::encode(root);
                    heap.blocks.resize(
                        len.saturating_sub(1).div_ceil($branch),
                        <$block>::filled(<$storage>::MIN),
                    );
                    for (index, &value) in values.iter().enumerate() {
                        // SAFETY: the remainder selects a lane of this block.
                        unsafe {
                            heap.blocks[index / $branch].set(index % $branch, Self::encode(value))
                        };
                    }
                    heap.heapify();
                }
                heap
            }

            #[inline(always)]
            fn encode(value: $value) -> $storage {
                ($encode)(value)
            }

            #[inline(always)]
            fn decode(value: $storage) -> $value {
                ($decode)(value)
            }

            /// # Safety
            /// `index < self.len`.
            #[inline(always)]
            unsafe fn key(&self, index: usize) -> $storage {
                if index == 0 {
                    self.root
                } else {
                    // SAFETY: the occupied index identifies a stored block and the remainder is a valid lane.
                    unsafe {
                        self.blocks.get_unchecked((index - 1) / $branch).get((index - 1) % $branch)
                    }
                }
            }

            /// # Safety
            /// `index < self.len`, and its slot has been allocated.
            #[inline(always)]
            unsafe fn set_key(&mut self, index: usize, value: $storage) {
                if index == 0 {
                    self.root = value;
                } else {
                    // SAFETY: the allocated index names a stored block and the remainder is a valid lane.
                    unsafe {
                        self.blocks.get_unchecked_mut((index - 1) / $branch)
                            .set((index - 1) % $branch, value)
                    };
                }
            }

            /// # Safety
            /// `hole < self.len`, and `max_index` returns the first maximum lane of a block.
            #[inline(always)]
            unsafe fn sift_down_by<F>(&mut self, mut hole: usize, value: $storage, mut max_index: F)
            where
                F: FnMut(&$block) -> usize,
            {
                if self.len <= 1 {
                    // SAFETY: the caller guarantees an occupied hole.
                    unsafe { self.set_key(hole, value) };
                    return;
                }
                let last_parent = (self.len - 2) / $branch;
                while hole <= last_parent {
                    // SAFETY: the loop condition guarantees a child block.
                    let block = unsafe { self.blocks.get_unchecked(hole) };
                    let lane = max_index(block);
                    // SAFETY: the first maximum selects a real lane: real children precede
                    // padding, and padding is the type minimum.
                    let child_key = unsafe { block.get(lane) };
                    if child_key <= value {
                        break;
                    }
                    // SAFETY: the hole is the caller's occupied index or a real child.
                    unsafe { self.set_key(hole, child_key) };
                    hole = hole * $branch + lane + 1;
                }
                // SAFETY: the hole is the caller's occupied index or a real child.
                unsafe { self.set_key(hole, value) };
            }

            /// # Safety
            /// `max_index` returns the first maximum lane of a block.
            #[inline(always)]
            unsafe fn heapify_by(&mut self, mut max_index: impl FnMut(&$block) -> usize) {
                if self.len <= 1 {
                    return;
                }
                for parent in (0..=(self.len - 2) / $branch).rev() {
                    // SAFETY: parent is occupied and the caller guarantees the first maximum.
                    unsafe {
                        let value = self.key(parent);
                        self.sift_down_by(parent, value, &mut max_index);
                    }
                }
            }
        }

        impl Default for $name {
            fn default() -> Self {
                Self::new()
            }
        }

        impl From<Vec<$value>> for $name {
            fn from(values: Vec<$value>) -> Self {
                Self::build(values $(, $field_value)*)
            }
        }

        impl Extend<$value> for $name {
            fn extend<I>(&mut self, iter: I)
            where
                I: IntoIterator<Item = $value>,
            {
                for value in iter {
                    self.push(value);
                }
            }
        }

        impl FromIterator<$value> for $name {
            fn from_iter<I>(iter: I) -> Self
            where
                I: IntoIterator<Item = $value>,
            {
                let values: Vec<_> = iter.into_iter().collect();
                Self::from(values)
            }
        }
    };
}

define_dary_heap!(
    DaryHeapU32,
    "A cache-line-oriented 16-ary max-heap for medium-to-large 32-bit heaps. `BinaryHeap` can be faster for small heaps and monotone replacements.",
    u32,
    u32,
    16,
    HeapBlock<u32, 16>,
    encode = |value| value,
    decode = |value| value,
    backend: SimdBackend = simd_backend(),
);
define_dary_heap!(
    DaryHeapI32,
    "A cache-line-oriented 16-ary max-heap for medium-to-large 32-bit heaps. `BinaryHeap` can be faster for small heaps and monotone replacements.",
    i32,
    u32,
    16,
    HeapBlock<u32, 16>,
    encode = |value: i32| value as u32 ^ (1 << 31),
    decode = |value: u32| (value ^ (1 << 31)) as i32,
    backend: SimdBackend = simd_backend(),
);
define_dary_heap!(
    DaryHeapU64,
    "A cache-line-oriented 8-ary max-heap for large 64-bit heaps. `BinaryHeap` can be faster for small heaps and monotone replacements.",
    u64,
    u64,
    8,
    HeapBlock<u64, 8>,
    encode = |value| value,
    decode = |value| value,
    backend: SimdBackend = simd_backend(),
);
define_dary_heap!(
    DaryHeapI64,
    "A cache-line-oriented 8-ary max-heap for large 64-bit heaps. `BinaryHeap` can be faster for small heaps and monotone replacements.",
    i64,
    u64,
    8,
    HeapBlock<u64, 8>,
    encode = |value: i64| value as u64 ^ (1 << 63),
    decode = |value: u64| (value ^ (1 << 63)) as i64,
    backend: SimdBackend = simd_backend(),
);
define_dary_heap!(
    DaryHeapU128,
    "A cache-line-oriented 4-ary max-heap for large full-width 128-bit heaps. `BinaryHeap` can be faster for small heaps, monotone replacements, and heavily repeated keys.",
    u128,
    u128,
    4,
    U128HeapBlock,
    encode = |value| value,
    decode = |value| value,
    backend: SimdBackend = simd_backend(),
);
define_dary_heap!(
    DaryHeapI128,
    "A cache-line-oriented 4-ary max-heap for large full-width 128-bit heaps. `BinaryHeap` can be faster for small heaps, monotone replacements, and heavily repeated keys.",
    i128,
    u128,
    4,
    U128HeapBlock,
    encode = |value: i128| value as u128 ^ (1 << 127),
    decode = |value: u128| (value ^ (1 << 127)) as i128,
    backend: SimdBackend = simd_backend(),
);

macro_rules! heap_operations {
    ($value:ty, $sift:ident, $heapify:ident, $max:expr; $(#[$attr:meta])*) => {
        /// # Safety
        /// `hole < self.len`, and any target features on this function are supported.
        $(#[$attr])*
        unsafe fn $sift(&mut self, hole: usize, value: $value) {
            // SAFETY: the caller bounds the hole; the selector returns the first maximum.
            unsafe { self.sift_down_by(hole, value, $max) }
        }

        $(#[$attr])*
        fn $heapify(&mut self) {
            // SAFETY: the selector returns the first maximum.
            unsafe { self.heapify_by($max) }
        }
    };
}

macro_rules! impl_simd_heap {
    (
        ($($name:ident),+), $value:ty, $avx512_features:literal, $avx2_sift:literal,
        $max_scalar:expr, $max_avx2:expr, $max_avx512:expr
    ) => {$(
        impl $name {
            heap_operations!($value, sift_down_scalar, heapify_scalar, $max_scalar;
                #[inline(always)]
            );
            heap_operations!($value, sift_down_avx2, heapify_avx2, $max_avx2;
                #[cfg(target_arch = "x86_64")]
                #[target_feature(enable = "avx2")]
            );
            heap_operations!($value, sift_down_avx512, heapify_avx512, $max_avx512;
                #[cfg(target_arch = "x86_64")]
                #[target_feature(enable = $avx512_features)]
            );

            /// # Safety
            /// `hole < self.len`.
            #[inline]
            unsafe fn sift_down(&mut self, hole: usize, value: $value) {
                #[cfg(target_arch = "x86_64")]
                // SAFETY: the caller bounds the hole, and construction checks the backend.
                unsafe {
                    match self.backend {
                        SimdBackend::Avx2 if $avx2_sift => self.sift_down_avx2(hole, value),
                        SimdBackend::Avx512 => self.sift_down_avx512(hole, value),
                        _ => self.sift_down_scalar(hole, value),
                    }
                }
                #[cfg(not(target_arch = "x86_64"))]
                // SAFETY: the caller bounds the hole.
                unsafe { self.sift_down_scalar(hole, value) };
            }

            #[inline]
            fn heapify(&mut self) {
                #[cfg(target_arch = "x86_64")]
                match self.backend {
                    // SAFETY: construction checks the AVX2 feature.
                    SimdBackend::Avx2 => unsafe { self.heapify_avx2() },
                    // SAFETY: construction checks the AVX-512 features.
                    SimdBackend::Avx512 => unsafe { self.heapify_avx512() },
                    SimdBackend::Scalar => self.heapify_scalar(),
                }
                #[cfg(not(target_arch = "x86_64"))]
                self.heapify_scalar();
            }
        }
    )+};
}

impl_simd_heap!(
    (DaryHeapU32, DaryHeapI32),
    u32,
    "avx512f",
    true,
    |block: &HeapBlock<u32, 16>| max_index(&block.0),
    |block: &HeapBlock<u32, 16>| simd::max_index_u32x16_avx2(&block.0),
    |block: &HeapBlock<u32, 16>| simd::max_index_u32x16_avx512(&block.0)
);
impl_simd_heap!(
    (DaryHeapU64, DaryHeapI64),
    u64,
    "avx512f",
    true,
    |block: &HeapBlock<u64, 8>| max_index(&block.0),
    |block: &HeapBlock<u64, 8>| simd::max_index_u64x8_avx2(&block.0),
    |block: &HeapBlock<u64, 8>| simd::max_index_u64x8_avx512(&block.0)
);
impl_simd_heap!(
    (DaryHeapU128, DaryHeapI128),
    u128,
    "avx512f,avx512vl",
    false,
    max_index_u128,
    |block: &U128HeapBlock| simd::max_index_u128x4_avx2(&block.low, &block.high),
    |block: &U128HeapBlock| simd::max_index_u128x4_avx512(&block.low, &block.high)
);

#[cfg(kani)]
mod verification {
    use super::*;

    #[cfg(kani)]
    #[kani::proof]
    #[kani::unwind(6)]
    fn proof_u128_block() {
        let values: [u128; 4] = kani::any();
        let len: u8 = kani::any();
        kani::assume(0 < len && len <= 4);
        let mut block = U128HeapBlock::filled(0);
        for i in 0..len as usize {
            // SAFETY: the assumption bounds len by the block width.
            unsafe { block.set(i, values[i]) };
        }
        let maximum = max_index_u128(&block);
        kani::assert(
            maximum < len as usize,
            "For every nonempty partially filled four-lane u128 block, scalar maximum selection chooses an occupied lane even when all real values equal the zero padding",
        );
        for i in 0..4 {
            // SAFETY: i is in the block and the assertion above bounds maximum.
            let (value, max_value) = unsafe { (block.get(i), block.get(maximum)) };
            kani::assert(
                value == if i < len as usize { values[i] } else { 0 },
                "Split high and low u64 storage preserves every u128 value and leaves padding zero",
            );
            kani::assert(
                max_value >= value && (max_value != value || maximum <= i),
                "Scalar u128 maximum selection returns the first maximum over the full 128-bit domain",
            );
        }
        kani::cover!(len == 1 && values[0] == 0);
        kani::cover!(len == 4 && values[3] == u128::MAX && maximum == 3);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::Xorshift;
    #[cfg(target_arch = "x86_64")]
    use crate::tools::avx512_supported;
    use crate::tools::testutil::exhaustive_sequences;
    use std::collections::BinaryHeap;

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
    fn test_dary_heap() {
        let mut rng = Xorshift::default();
        for len in [0, 1, 7, 8, 15, 16, 17, 255, 256, 257, 4095, 4096, 4097] {
            let mut values: Vec<_> = (0..len).map(|_| rng.rand64() as u32).collect();
            values.extend([0, u32::MAX, u32::MAX]);
            for backend in backends() {
                let mut actual = DaryHeapU32::build(values.clone(), backend);
                let mut expected = BinaryHeap::from(values.clone());
                while !expected.is_empty() {
                    assert_eq!(actual.pop(), expected.pop());
                }
                assert_eq!(actual.pop(), None);
            }
        }

        for backend in backends() {
            let mut actual = DaryHeapU32::empty(10_000, backend);
            let mut expected = BinaryHeap::new();
            for _ in 0..20_000 {
                match rng.rand(3) {
                    0 => {
                        let value = rng.rand64() as u32;
                        actual.push(value);
                        expected.push(value);
                    }
                    1 => assert_eq!(actual.pop(), expected.pop()),
                    _ => {
                        let value = rng.rand64() as u32;
                        let old = expected.pop();
                        expected.push(value);
                        assert_eq!(actual.replace(value), old);
                    }
                }
                assert_eq!(actual.peek(), expected.peek().copied());
                assert_eq!(actual.len(), expected.len());
            }
        }

        for backend in backends() {
            let values: Vec<_> = (0..4097)
                .map(|_| rng.rand64() as i32)
                .chain([i32::MIN, 0, i32::MAX, i32::MAX])
                .collect();
            let mut actual = DaryHeapI32::build(values.clone(), backend);
            let mut expected = BinaryHeap::from(values);
            while !expected.is_empty() {
                assert_eq!(actual.pop(), expected.pop());
            }
        }

        macro_rules! check_heap {
            ($heap:ty, $value:ty, $values:expr $(, $backend:expr)?) => {{
                let values: Vec<$value> = ($values).collect();
                let mut actual = <$heap>::build(values.clone() $(, $backend)?);
                let mut expected = BinaryHeap::from(values);
                while !expected.is_empty() {
                    assert_eq!(actual.pop(), expected.pop());
                }
            }};
        }

        for backend in backends() {
            check_heap!(
                DaryHeapU64,
                u64,
                (0..1025).map(|_| rng.rand64()).chain([0, u64::MAX]),
                backend
            );
            check_heap!(
                DaryHeapI64,
                i64,
                (0..1025)
                    .map(|_| rng.rand64() as i64)
                    .chain([i64::MIN, i64::MAX]),
                backend
            );
        }
        for backend in backends() {
            check_heap!(
                DaryHeapU128,
                u128,
                (0..1025)
                    .map(|_| (rng.rand64() as u128) << 64 | rng.rand64() as u128)
                    .chain([0, u128::MAX]),
                backend
            );
            check_heap!(
                DaryHeapI128,
                i128,
                (0..1025)
                    .map(|_| ((rng.rand64() as u128) << 64 | rng.rand64() as u128) as i128)
                    .chain([i128::MIN, i128::MAX]),
                backend
            );
        }

        for values in exhaustive_sequences([0u32, 1, u32::MAX], 0..=6) {
            for backend in backends() {
                let mut actual = DaryHeapU32::build(values.clone(), backend);
                let mut cleared = actual.clone();
                cleared.clear();
                assert_eq!(cleared.len(), 0);
                assert!(cleared.is_empty());
                assert_eq!(cleared.peek(), None);
                assert_eq!(cleared.pop(), None);
                cleared.extend(values.iter().copied());
                let mut expected = BinaryHeap::from(values.clone());
                while let Some(value) = expected.pop() {
                    assert_eq!(actual.pop(), Some(value));
                    assert_eq!(cleared.pop(), Some(value));
                }
                assert_eq!(actual.pop(), None);
                assert_eq!(cleared.pop(), None);
                assert!(actual.is_empty());
                let value: u32 = rng.random(..);
                assert_eq!(actual.replace(value), None);
                assert_eq!(actual.peek(), Some(value));
            }
        }
    }
}
