use super::{FastPrint, ScanSource};
use std::{
    fmt,
    fs::File,
    io::{Read, Write, stdout},
    marker::PhantomData,
    os::fd::AsFd,
    ptr,
    str::FromStr,
};

#[inline(always)]
fn low_byte_mask(word: u64) -> u64 {
    word.wrapping_sub(0x2121_2121_2121_2121) & !word & 0x8080_8080_8080_8080
}

#[inline(always)]
fn first_whitespace(word: u64) -> Option<usize> {
    let low = low_byte_mask(word);
    if low == 0 {
        return None;
    }
    // Borrows only affect bytes after the first byte at most ASCII space.
    let i = (low.trailing_zeros() / 8) as usize;
    const WHITESPACE: u64 = (1 << b'\t') | (1 << b'\n') | (1 << 12) | (1 << b'\r') | (1 << b' ');
    if WHITESPACE.wrapping_shr((word >> (8 * i)) as u32) & 1 != 0 {
        Some(i)
    } else {
        word.to_le_bytes()[i + 1..]
            .iter()
            .position(u8::is_ascii_whitespace)
            .map(|offset| i + 1 + offset)
    }
}

#[cfg(target_arch = "x86_64")]
macro_rules! token_prefix {
    ($name:ident, $features:literal, $width:literal, $low:expr) => {
        #[target_feature(enable = $features)]
        fn $name(bytes: &[u8]) -> (usize, bool) {
            use std::arch::x86_64::*;
            let mut offset = 0;
            for block in bytes.as_chunks::<$width>().0 {
                let low = $low(block);
                if low != 0 {
                    return (offset + low.trailing_zeros() as usize, true);
                }
                offset += $width;
            }
            (offset, false)
        }
    };
}

#[cfg(target_arch = "x86_64")]
token_prefix!(token_prefix_avx2, "avx2", 32, |block: &[u8; 32]| {
    // SAFETY: the block holds 32 initialized bytes.
    let bytes = unsafe { _mm256_loadu_si256(block.as_ptr().cast()) };
    let offsets = _mm256_sub_epi8(bytes, _mm256_set1_epi8(9));
    let controls = _mm256_cmpeq_epi8(_mm256_min_epu8(offsets, _mm256_set1_epi8(4)), offsets);
    let vt = _mm256_cmpeq_epi8(bytes, _mm256_set1_epi8(11));
    let space = _mm256_cmpeq_epi8(bytes, _mm256_set1_epi8(32));
    _mm256_movemask_epi8(_mm256_or_si256(space, _mm256_andnot_si256(vt, controls)))
});

#[cfg(target_arch = "x86_64")]
token_prefix!(
    token_prefix_avx512,
    "avx512f,avx512bw",
    64,
    |block: &[u8; 64]| {
        // SAFETY: the block holds 64 initialized bytes.
        let bytes = unsafe { _mm512_loadu_si512(block.as_ptr().cast()) };
        let offsets = _mm512_sub_epi8(bytes, _mm512_set1_epi8(9));
        let controls = _mm512_cmple_epu8_mask(offsets, _mm512_set1_epi8(4));
        let vt = _mm512_cmpeq_epi8_mask(bytes, _mm512_set1_epi8(11));
        let space = _mm512_cmpeq_epi8_mask(bytes, _mm512_set1_epi8(32));
        space | (controls & !vt)
    }
);

#[cfg(target_arch = "x86_64")]
/// # Safety
/// The pointer must cover sixteen initialized bytes.
#[inline]
#[target_feature(enable = "sse2")]
unsafe fn short_whitespace16(ptr: *const u8) -> Option<usize> {
    use std::arch::x86_64::*;
    // SAFETY: the input covers the unaligned load.
    let bytes = unsafe { _mm_loadu_si128(ptr.cast()) };
    let offsets = _mm_sub_epi8(bytes, _mm_set1_epi8(9));
    let controls = _mm_cmpeq_epi8(_mm_min_epu8(offsets, _mm_set1_epi8(4)), offsets);
    let vt = _mm_cmpeq_epi8(bytes, _mm_set1_epi8(11));
    let space = _mm_cmpeq_epi8(bytes, _mm_set1_epi8(32));
    let mask = _mm_movemask_epi8(_mm_or_si128(space, _mm_andnot_si128(vt, controls))) as u32;
    (mask != 0).then(|| mask.trailing_zeros() as usize)
}

#[cfg(target_arch = "x86_64")]
#[inline(never)]
fn token_prefix_simd(bytes: &[u8]) -> (usize, bool) {
    if bytes.len() >= 64
        && is_x86_feature_detected!("avx512f")
        && is_x86_feature_detected!("avx512bw")
    {
        // SAFETY: AVX-512F and AVX-512BW were detected above.
        unsafe { token_prefix_avx512(bytes) }
    } else if bytes.len() >= 32 && is_x86_feature_detected!("avx2") {
        // SAFETY: AVX2 was detected above.
        unsafe { token_prefix_avx2(bytes) }
    } else {
        (0, false)
    }
}

#[cfg(target_os = "linux")]
use std::ffi::{c_int, c_void};

#[cfg(target_os = "linux")]
unsafe extern "C" {
    fn mmap(
        addr: *mut c_void,
        len: usize,
        prot: c_int,
        flags: c_int,
        fd: c_int,
        offset: isize,
    ) -> *mut c_void;
    fn munmap(addr: *mut c_void, len: usize) -> c_int;
    fn getpagesize() -> c_int;
}

/// Token reader for little-endian targets. Integer reads require a decimal
/// representation that fits the requested type, with at most that type's maximum
/// number of digits and an optional `-` for signed types.
///
/// Every read, including iterator reads, must start at an available token.
/// Counted reads require the full declared number of valid records.
/// Reads consume exactly one trailing ASCII whitespace byte. `parse` and
/// `ScanSource` require UTF-8. Slices returned by `bytes` must not outlive the input
/// allocation. `bytes` and `parse` may also read an empty field at a delimiter.
pub struct FastInput<'input> {
    ptr: *const u8,
    end: *const u8,
    _marker: PhantomData<&'input [u8]>,
}

const DECIMAL_POWERS: [u32; 9] = [
    1, 10, 100, 1000, 10000, 100000, 1000000, 10000000, 100000000,
];

#[inline(always)]
fn decimal8(digits: u64) -> u32 {
    let pairs = digits.wrapping_mul(10).wrapping_add(digits >> 8) & 0x00ff_00ff_00ff_00ff;
    let fours = pairs.wrapping_mul(100).wrapping_add(pairs >> 16) & 0x0000_ffff_0000_ffff;
    fours.wrapping_mul(10000).wrapping_add(fours >> 32) as u32
}

#[cfg(target_arch = "x86_64")]
#[inline]
#[target_feature(enable = "avx2")]
fn decimal_groups_avx2(digits: std::arch::x86_64::__m256i) -> std::arch::x86_64::__m256i {
    use std::arch::x86_64::*;
    let pairs = _mm256_maddubs_epi16(digits, _mm256_set1_epi16(0x010a));
    _mm256_madd_epi16(pairs, _mm256_set1_epi32(0x00010064))
}

macro_rules! impl_extend_decimal {
    ($name:ident, $ty:ident, $signed:literal) => {
        /// Appends `count` decimal integers to `values`.
        ///
        /// # Safety
        #[doc = concat!("The next `count` tokens must satisfy this reader's `", stringify!($ty), "` input requirements.")]
        pub unsafe fn $name(&mut self, values: &mut Vec<$ty>, count: usize) {
            values.reserve(count);
            unsafe {
                self.fill_decimals::<$signed>(values.spare_capacity_mut().as_mut_ptr().cast(), count);
                values.set_len(values.len() + count);
            }
        }
    };
}

macro_rules! impl_read_signed {
    ($($signed:ident => $unsigned:ident),* $(,)?) => {$(
        /// # Safety
        #[doc = concat!("The next token must meet this reader's `", stringify!($signed), "` input requirements.")]
        #[inline]
        pub unsafe fn $signed(&mut self) -> $signed {
            // SAFETY: the optional minus and the unsigned magnitude belong to the valid token.
            unsafe {
                let negative = *self.ptr == b'-';
                self.ptr = self.ptr.add(negative as usize);
                let value = self.$unsigned() as $signed;
                if negative { value.wrapping_neg() } else { value }
            }
        }
    )*};
}

impl<'input> FastInput<'input> {
    /// Reads all of stdin and retains its storage until process exit.
    ///
    /// # Safety
    /// Call before any other stdin reads. A mapped input file must not be modified
    /// while its contents or slices returned by this reader are in use.
    /// Subsequent `ScanSource` reads must satisfy this type's token requirements.
    pub unsafe fn stdin() -> Self {
        let mut stdin = File::from(std::io::stdin().as_fd().try_clone_to_owned().unwrap());
        #[cfg(target_os = "linux")]
        unsafe {
            if let Ok(metadata) = stdin.metadata()
                && metadata.is_file()
                && metadata.len() != 0
            {
                let len = metadata.len() as usize;
                let page = getpagesize() as usize;
                let mapped = len.div_ceil(page) * page;
                let reserved = mapped + page;
                // MAP_PRIVATE | MAP_ANONYMOUS reserves an initialized page after EOF.
                let region = mmap(ptr::null_mut(), reserved, 1, 2 | 0x20, -1, 0);
                if region as isize != -1 {
                    // MAP_FIXED replaces only the file portion of our own reservation.
                    if mmap(region, len, 1, 2 | 0x10, 0, 0) as isize != -1 {
                        return FastInput {
                            ptr: region.cast(),
                            end: region.cast::<u8>().add(len),
                            _marker: PhantomData,
                        };
                    }
                    assert_eq!(munmap(region, reserved), 0);
                }
            }
        }
        let mut buf = Vec::new();
        stdin.read_to_end(&mut buf).unwrap();
        let len = buf.len();
        buf.resize(len + 16, b' ');
        let ptr = Box::into_raw(buf.into_boxed_slice()).cast::<u8>();
        FastInput {
            ptr,
            end: unsafe { ptr.add(len) },
            _marker: PhantomData,
        }
    }

    /// # Safety
    /// `s` must contain at least 16 initialized padding bytes after its final
    /// token delimiter. Its allocation must remain valid and unchanged while
    /// this reader or any slices returned by it are in use.
    /// Subsequent `ScanSource` reads must satisfy this type's token requirements.
    pub unsafe fn from_slice(s: &'input [u8]) -> Self {
        FastInput {
            ptr: s.as_ptr(),
            end: unsafe { s.as_ptr().add(s.len() - 16) },
            _marker: PhantomData,
        }
    }

    /// Skips ASCII whitespace without advancing beyond the input.
    #[inline]
    pub fn skip_whitespace(&mut self) {
        unsafe {
            while self.ptr < self.end && (*self.ptr).is_ascii_whitespace() {
                self.ptr = self.ptr.add(1);
            }
        }
    }

    #[inline]
    unsafe fn fetch_ud4(&mut self) -> u16 {
        unsafe {
            let mut x: u32 = ptr::read_unaligned(self.ptr as *const u32);
            x ^= 0x30303030;
            let tmp = (x & 0xf0f0f0f0).trailing_zeros() >> 3;
            x <<= 32 - (tmp << 3);
            x = x.wrapping_mul(10).wrapping_add(x >> 8) & 0x00ff00ff;
            x = x.wrapping_mul(100).wrapping_add(x >> 16) & 0x0000ffff;
            self.ptr = self.ptr.add((tmp + 1) as usize);
            x as u16
        }
    }

    /// # Safety
    /// A valid decimal token of one to eight digits must follow, with input padding.
    #[inline]
    unsafe fn fetch_ud8(&mut self) -> u32 {
        // SAFETY: the token and padding cover the load and the advance past its delimiter.
        unsafe {
            let digits = self.ptr.cast::<u64>().read_unaligned() ^ 0x3030_3030_3030_3030;
            let len = (digits & 0xf0f0_f0f0_f0f0_f0f0).trailing_zeros() / 8;
            self.ptr = self.ptr.add(len as usize + 1);
            decimal8(digits << (64 - 8 * len))
        }
    }

    #[inline]
    pub unsafe fn u8(&mut self) -> u8 {
        unsafe { self.fetch_ud4() as u8 }
    }

    #[inline]
    pub unsafe fn u16(&mut self) -> u16 {
        unsafe { self.fetch_ud8() as u16 }
    }

    /// 0..=99_999_999
    #[inline]
    pub unsafe fn u32_small(&mut self) -> u32 {
        unsafe { self.fetch_ud8() }
    }

    /// # Safety
    /// The next token must meet this reader's `u32` input requirements.
    #[inline]
    pub unsafe fn u32(&mut self) -> u32 {
        // SAFETY: the token and padding cover both loads and the delimiter advance.
        unsafe {
            let x = u64::from_le(ptr::read_unaligned(self.ptr.cast())) ^ 0x3030303030303030;
            let mask = x & 0xf0f0f0f0f0f0f0f0;
            if mask != 0 {
                let len = mask.trailing_zeros() / 8;
                self.ptr = self.ptr.add(len as usize + 1);
                decimal8(x << (64 - 8 * len))
            } else {
                let x = decimal8(x);
                let y = u16::from_le(ptr::read_unaligned(self.ptr.add(8).cast())) ^ 0x3030;
                if y & 0xf0f0 == 0 {
                    self.ptr = self.ptr.add(11);
                    x * 100 + ((y.wrapping_mul(10).wrapping_add(y >> 8)) & 0xff) as u32
                } else if y & 0xf0 == 0 {
                    self.ptr = self.ptr.add(10);
                    x * 10 + (y & 0xff) as u32
                } else {
                    self.ptr = self.ptr.add(9);
                    x
                }
            }
        }
    }

    impl_extend_decimal!(extend_u32, u32, false);
    impl_extend_decimal!(extend_i32, i32, true);

    /// # Safety
    /// The next `count` tokens must meet the reader's `i32` or `u32` contract,
    /// according to `SIGNED`. The destination must be aligned, writable for
    /// `count` elements, and disjoint from the input.
    pub unsafe fn fill_decimals<const SIGNED: bool>(&mut self, dst: *mut u32, count: usize) {
        #[cfg(target_arch = "x86_64")]
        let written = if count >= Self::DECIMAL_BATCH && is_x86_feature_detected!("avx2") {
            // SAFETY: AVX2 is available, and the caller guarantees the tokens and destination.
            unsafe { self.extend_decimal_avx2::<SIGNED>(dst, count) }
        } else {
            0
        };
        #[cfg(not(target_arch = "x86_64"))]
        let written = 0;
        // SAFETY: the caller guarantees the remaining tokens and destination slots.
        unsafe { self.fill_decimal_tail::<SIGNED>(dst, written..count) };
    }

    /// # Safety
    /// The destination must be aligned, writable for the given indices, and disjoint from
    /// the input. The next `indices.len()` tokens must meet the chosen type's contract.
    #[inline]
    unsafe fn fill_decimal_tail<const SIGNED: bool>(
        &mut self,
        dst: *mut u32,
        indices: std::ops::Range<usize>,
    ) {
        for i in indices {
            // SAFETY: the caller provides a valid token and destination slot for each index.
            unsafe {
                let value = if SIGNED {
                    self.i32() as u32
                } else {
                    self.u32()
                };
                dst.add(i).write(value);
            }
        }
    }

    pub const DECIMAL_BATCH: usize = 256;
    pub const WIDE_DECIMAL_BATCH: usize = 544;

    #[cfg(target_arch = "x86_64")]
    /// # Safety
    /// The input and destination must meet the contract of `fill_decimals`.
    #[target_feature(enable = "avx2")]
    unsafe fn extend_decimal_avx2<const SIGNED: bool>(
        &mut self,
        dst: *mut u32,
        count: usize,
    ) -> usize {
        use std::arch::x86_64::*;
        const CHUNK: usize = 1 << 16;
        const PATTERNS: [(u128, u128); 12] = const {
            let mut patterns = [(0, 0); 12];
            let mut s = 2;
            while s <= 11 {
                let mask = (1u128 << (8 * s)) - 1;
                patterns[s] = (mask, (mask / ((1 << s) - 1)) << (s - 1));
                s += 1;
            }
            patterns
        };
        #[inline]
        #[target_feature(enable = "avx2")]
        fn groups<const SIGNED: bool>(windows: __m256i, rows: __m256i) -> __m256i {
            let digits = _mm256_shuffle_epi8(
                _mm256_subs_epu8(windows, _mm256_set1_epi8(b'0' as i8)),
                rows,
            );
            let groups = decimal_groups_avx2(digits);
            if SIGNED {
                let first =
                    _mm256_and_si256(_mm256_shuffle_epi32::<0>(windows), _mm256_set1_epi32(255));
                _mm256_sign_epi32(
                    groups,
                    _mm256_sub_epi32(first, _mm256_set1_epi32(i32::from(b'0') - 1)),
                )
            } else {
                groups
            }
        }
        #[inline]
        #[target_feature(enable = "avx2")]
        fn combine(g0: __m256i, g1: __m256i, g2: __m256i, g3: __m256i) -> __m256i {
            let k = _mm256_set1_epi32(0x00012710);
            let h01 = _mm256_castsi256_ps(_mm256_madd_epi16(_mm256_packs_epi32(g0, g1), k));
            let h23 = _mm256_castsi256_ps(_mm256_madd_epi16(_mm256_packs_epi32(g2, g3), k));
            let high = _mm256_castps_si256(_mm256_shuffle_ps::<0x88>(h01, h23));
            let low = _mm256_castps_si256(_mm256_shuffle_ps::<0xdd>(h01, h23));
            _mm256_add_epi32(_mm256_mullo_epi32(high, _mm256_set1_epi32(100000000)), low)
        }
        /// # Safety
        /// Two valid tokens with delimiters and at least 32 initialized bytes
        /// must be available at `input`.
        #[inline]
        #[target_feature(enable = "avx2")]
        unsafe fn two_tokens<const SIGNED: bool>(input: &mut *const u8) -> __m256i {
            // SAFETY: both tokens and both loads fit in the caller's span.
            unsafe {
                let bytes = _mm256_loadu_si256((*input).cast());
                let separators =
                    _mm256_movemask_epi8(_mm256_cmpgt_epi8(_mm256_set1_epi8(33), bytes)) as u32;
                let first = separators.trailing_zeros() as usize;
                let second = (separators & (separators - 1)).trailing_zeros() as usize;
                let windows = _mm256_inserti128_si256::<1>(
                    bytes,
                    _mm_loadu_si128((*input).add(first + 1).cast()),
                );
                let rows = _mm256_set_m128i(
                    _mm_loadu_si128(FastInput::SHUFFLE.as_ptr().add(second - first - 1).cast()),
                    _mm_loadu_si128(FastInput::SHUFFLE.as_ptr().add(first).cast()),
                );
                *input = (*input).add(second + 1);
                groups::<SIGNED>(windows, rows)
            }
        }
        // SAFETY: the remaining count bounds the input loads and the output
        // partitions, including rounding each input partition to a delimiter.
        unsafe {
            let mut written = 0;
            while count - written >= Self::DECIMAL_BATCH {
                let width = |p: *const u8| {
                    _mm256_movemask_epi8(_mm256_cmpgt_epi8(
                        _mm256_set1_epi8(b'0' as i8),
                        _mm256_loadu_si256(p.cast()),
                    )) as u32
                };
                let stride = width(self.ptr).trailing_zeros() as usize + 1;
                if (2..=11).contains(&stride) {
                    let (mask, pattern) = PATTERNS[stride];
                    let row = _mm256_broadcastsi128_si256(_mm_loadu_si128(
                        Self::SHUFFLE.as_ptr().add(stride - 1).cast(),
                    ));
                    // 48 remaining fields cover all 96 bytes, including single-digit fields.
                    while count - written >= 48 {
                        let p = self.ptr;
                        let separators = u128::from(width(p))
                            | (u128::from(width(p.add(32))) << 32)
                            | (u128::from(width(p.add(64))) << 64);
                        if separators & mask != pattern {
                            break;
                        }
                        let pair = |i| {
                            groups::<false>(
                                _mm256_set_m128i(
                                    _mm_loadu_si128(p.add((i + 4) * stride).cast()),
                                    _mm_loadu_si128(p.add(i * stride).cast()),
                                ),
                                row,
                            )
                        };
                        let v = combine(pair(0), pair(1), pair(2), pair(3));
                        _mm256_storeu_si256(dst.add(written).cast(), v);
                        self.ptr = p.add(8 * stride);
                        written += 8;
                    }
                    if count - written < Self::DECIMAL_BATCH {
                        break;
                    }
                }
                // Each quarter has at most chunk / 8 fields before rounding its end
                // to a delimiter. Reserve 16 extra slots per lane inside the destination.
                let chunk = CHUNK.min(2 * (count - written - 64)) & !3;
                let capacity = chunk / 8 + 16;
                let mut end = [self.ptr; 4];
                for (k, end) in end.iter_mut().enumerate() {
                    let mut p = self.ptr.add(chunk * (k + 1) / 4);
                    while *p > b' ' {
                        p = p.add(1);
                    }
                    *end = p.add(1);
                }
                let mut input = [self.ptr, end[0], end[1], end[2]];
                let output: [*mut u32; 4] =
                    std::array::from_fn(|k| dst.add(written + k * capacity));
                let mut done = 0;
                loop {
                    let left = (0..4).map(|k| end[k].offset_from(input[k])).min().unwrap();
                    if left < 33 {
                        break;
                    }
                    // Leave one SIMD load after each pair of maximum-width fields.
                    let pair = if SIGNED { 24 } else { 22 };
                    for _ in 0..(left - 32) / pair + 1 {
                        let g0 = two_tokens::<SIGNED>(&mut input[0]);
                        let g1 = two_tokens::<SIGNED>(&mut input[1]);
                        let g2 = two_tokens::<SIGNED>(&mut input[2]);
                        let g3 = two_tokens::<SIGNED>(&mut input[3]);
                        let v = combine(g0, g1, g2, g3);
                        let q = _mm256_permutevar8x32_epi32(
                            v,
                            _mm256_setr_epi32(0, 4, 1, 5, 2, 6, 3, 7),
                        );
                        let pairs = [
                            _mm256_extract_epi64::<0>(q),
                            _mm256_extract_epi64::<1>(q),
                            _mm256_extract_epi64::<2>(q),
                            _mm256_extract_epi64::<3>(q),
                        ];
                        for (dst, pair) in output.into_iter().zip(pairs) {
                            ptr::write_unaligned(dst.add(done).cast::<i64>(), pair);
                        }
                        done += 2;
                    }
                }
                let mut lengths = [done; 4];
                for k in 0..4 {
                    self.ptr = input[k];
                    while self.ptr < end[k] {
                        let v = if SIGNED {
                            self.i32() as u32
                        } else {
                            self.u32()
                        };
                        output[k].add(lengths[k]).write(v);
                        lengths[k] += 1;
                    }
                }
                written += lengths[0];
                for k in 1..4 {
                    // Compaction can overlap this lane but cannot reach the next one.
                    ptr::copy(output[k], dst.add(written), lengths[k]);
                    written += lengths[k];
                }
                self.ptr = end[3];
            }
            written
        }
    }

    /// # Safety
    /// The next `count` tokens must meet the reader's `i64` or `u64` contract,
    /// according to `SIGNED`. The destination must be aligned, writable for
    /// `count` elements, and disjoint from the input.
    pub unsafe fn fill_wide_decimals<const SIGNED: bool>(&mut self, dst: *mut u64, count: usize) {
        #[cfg(target_arch = "x86_64")]
        if count >= Self::WIDE_DECIMAL_BATCH && is_x86_feature_detected!("avx2") {
            // SAFETY: AVX2 is available, and the caller guarantees the tokens and destination.
            unsafe { self.wide_decimals_avx2::<SIGNED>(dst, count) };
            return;
        }
        for i in 0..count {
            // SAFETY: each remaining token and destination slot are valid by contract.
            unsafe {
                let value = if SIGNED {
                    self.i64() as u64
                } else {
                    self.u64()
                };
                dst.add(i).write(value);
            }
        }
    }

    #[cfg(target_arch = "x86_64")]
    /// # Safety
    /// The next token must meet the i64 or u64 contract, according to `SIGNED`.
    #[inline]
    #[target_feature(enable = "avx2")]
    unsafe fn wide_decimal_avx2<const SIGNED: bool>(&mut self) -> u64 {
        // SAFETY: AVX2 is enabled and the caller supplies the valid decimal token.
        unsafe {
            let negative = SIGNED && *self.ptr == b'-';
            self.ptr = self.ptr.add(negative as usize);
            let digits = self.ptr.cast::<u64>().read_unaligned() ^ 0x3030_3030_3030_3030;
            let flags = digits & 0xf0f0_f0f0_f0f0_f0f0;
            let value = if flags != 0 {
                let len = flags.trailing_zeros() as usize / 8;
                self.ptr = self.ptr.add(len + 1);
                u64::from(decimal8(digits << (64 - 8 * len)))
            } else {
                let (prefix, len) = self.read_decimal16_avx2();
                self.finish_u64(prefix, len)
            };
            if negative {
                value.wrapping_neg()
            } else {
                value
            }
        }
    }

    #[cfg(target_arch = "x86_64")]
    /// # Safety
    /// The input and destination must meet the contract of `fill_wide_decimals`.
    #[target_feature(enable = "avx2")]
    unsafe fn wide_decimals_avx2<const SIGNED: bool>(&mut self, mut dst: *mut u64, count: usize) {
        use std::arch::x86_64::*;
        #[inline]
        #[target_feature(enable = "avx2")]
        fn classify(bytes: &[u8]) -> (usize, bool) {
            let mut fields = 0;
            let mut previous = 0;
            let mut long = 0;
            let (blocks, tail) = bytes.as_chunks::<32>();
            for block in blocks {
                // SAFETY: the block provides 32 initialized bytes.
                let bytes = unsafe { _mm256_loadu_si256(block.as_ptr().cast()) };
                let separators =
                    _mm256_movemask_epi8(_mm256_cmpgt_epi8(_mm256_set1_epi8(33), bytes)) as u32;
                fields += separators.count_ones() as usize;
                // Ten consecutive non-separators can straddle two 32-byte blocks.
                let digits = (u64::from(!separators) << 32) | u64::from(previous);
                let pairs = digits & (digits >> 1);
                let fours = pairs & (pairs >> 2);
                long |= fours & (fours >> 4) & (pairs >> 8);
                previous = !separators;
            }
            let mut run = previous.leading_ones();
            for &byte in tail {
                if byte <= b' ' {
                    fields += 1;
                    run = 0;
                } else {
                    run += 1;
                    long |= u64::from(run >= 10);
                }
            }
            (fields, long == 0)
        }

        /// # Safety
        /// `p` must begin with four valid tokens and cover 96 initialized bytes.
        /// `dst` must be aligned, writable for four u64s, and disjoint from the input.
        #[inline]
        #[target_feature(enable = "avx2")]
        unsafe fn four<const SIGNED: bool>(p: *const u8, dst: *mut u64) -> usize {
            // SAFETY: all searches and loads fit within 96 bytes, and each result has a slot.
            unsafe {
                let separators = |q: *const u8| {
                    _mm256_movemask_epi8(_mm256_cmpgt_epi8(
                        _mm256_set1_epi8(33),
                        _mm256_loadu_si256(q.cast()),
                    )) as u32
                };
                // Three fields, including signs and separators, fit in 63 bytes.
                let mut mask = u64::from(separators(p)) | (u64::from(separators(p.add(32))) << 32);
                let mut ends = [0; 4];
                for end in &mut ends[..3] {
                    *end = mask.trailing_zeros() as usize + 1;
                    mask &= mask - 1;
                }
                ends[3] = if mask == 0 {
                    65 + separators(p.add(64)).trailing_zeros() as usize
                } else {
                    mask.trailing_zeros() as usize + 1
                };
                let zero = _mm_set1_epi8(b'0' as i8);
                let mut parts = [(0, _mm_setzero_si128(), false); 4];
                let mut start = 0;
                for (i, end) in ends.into_iter().enumerate() {
                    let q = p.add(start);
                    let len = end - start - 1;
                    // Saturation turns a leading minus into a zero digit.
                    let first = _mm_subs_epu8(_mm_loadu_si128(q.cast()), zero);
                    let (prefix, digits) = if len <= 16 {
                        let shuffle = _mm_loadu_si128(FastInput::SHUFFLE.as_ptr().add(len).cast());
                        (0, _mm_shuffle_epi8(first, shuffle))
                    } else {
                        let mut prefix = (_mm_cvtsi128_si32(first) as u32) << ((20 - len) * 8);
                        prefix = prefix.wrapping_mul(10).wrapping_add(prefix >> 8) & 0x00ff00ff;
                        prefix = prefix.wrapping_mul(100).wrapping_add(prefix >> 16) & 0x0000ffff;
                        let last = _mm_sub_epi8(_mm_loadu_si128(p.add(end - 17).cast()), zero);
                        (u64::from(prefix) * 10000000000000000, last)
                    };
                    parts[i] = (prefix, digits, SIGNED && *q == b'-');
                    start = end;
                }
                for (i, &[(a, lo, neg_a), (b, hi, neg_b)]) in
                    parts.as_chunks::<2>().0.iter().enumerate()
                {
                    let quads = decimal_groups_avx2(_mm256_set_m128i(hi, lo));
                    let octets = _mm256_add_epi64(
                        _mm256_mul_epu32(quads, _mm256_set1_epi64x(10000)),
                        _mm256_srli_epi64::<32>(quads),
                    );
                    let tails = _mm256_add_epi64(
                        _mm256_mul_epu32(octets, _mm256_set1_epi64x(100000000)),
                        _mm256_srli_si256::<8>(octets),
                    );
                    let a = a + _mm256_extract_epi64::<0>(tails) as u64;
                    let b = b + _mm256_extract_epi64::<2>(tails) as u64;
                    dst.add(2 * i)
                        .write(if neg_a { a.wrapping_neg() } else { a });
                    dst.add(2 * i + 1)
                        .write(if neg_b { b.wrapping_neg() } else { b });
                }
                ends[3]
            }
        }

        let mut remaining = count;
        // SAFETY: the remaining token count bounds every input load and output batch.
        unsafe {
            while remaining >= Self::WIDE_DECIMAL_BATCH {
                if !classify(std::slice::from_raw_parts(self.ptr, 32)).1 {
                    // Even the last four-field read needs 48 fields for its 96-byte span.
                    let batch = (remaining - 44).min(512) & !3;
                    for i in (0..batch).step_by(4) {
                        self.ptr = self.ptr.add(four::<SIGNED>(self.ptr, dst.add(i)));
                    }
                    dst = dst.add(batch);
                    remaining -= batch;
                    continue;
                }
                // At least two bytes per token; the margin covers the last token's full width.
                let bytes = (2 * (remaining - 32)).min(1 << 17);
                let mut end = self.ptr.add(bytes);
                while *end > b' ' {
                    end = end.add(1);
                }
                end = end.add(1);
                let (n, narrow) = classify(std::slice::from_raw_parts(
                    self.ptr,
                    end.offset_from(self.ptr) as usize,
                ));
                if narrow {
                    // The upper half is scratch. Forward widening never overwrites an unread field.
                    let narrow_dst = dst.cast::<u32>().add(n);
                    // The classification limits each token to nine bytes, so all
                    // values fit their 32-bit type. The upper half holds n u32 slots.
                    let written = if n >= Self::DECIMAL_BATCH {
                        self.extend_decimal_avx2::<SIGNED>(narrow_dst, n)
                    } else {
                        0
                    };
                    self.fill_decimal_tail::<SIGNED>(narrow_dst, written..n);
                    for i in 0..n {
                        let x = narrow_dst.add(i).read();
                        dst.add(i).write(if SIGNED {
                            x as i32 as u64
                        } else {
                            u64::from(x)
                        });
                    }
                } else {
                    let mut i = 0;
                    // Each speculative 96-byte load stays within the remaining tokens.
                    while i + 48 <= n {
                        self.ptr = self.ptr.add(four::<SIGNED>(self.ptr, dst.add(i)));
                        i += 4;
                    }
                    for j in i..n {
                        dst.add(j).write(self.wide_decimal_avx2::<SIGNED>());
                    }
                }
                dst = dst.add(n);
                remaining -= n;
            }
            for i in 0..remaining {
                dst.add(i).write(self.wide_decimal_avx2::<SIGNED>());
            }
        }
    }

    #[inline]
    pub unsafe fn u64(&mut self) -> u64 {
        unsafe {
            let mut res;
            let mut x = ptr::read_unaligned(self.ptr as *const u64);
            x ^= 0x3030303030303030;
            if (x & 0xf0f0f0f0f0f0f0f0) == 0 {
                self.ptr = self.ptr.add(8);
                let mut y = ptr::read_unaligned(self.ptr as *const u64);
                x = x.wrapping_mul(10).wrapping_add(x >> 8) & 0x00ff00ff00ff00ff;
                x = x.wrapping_mul(100).wrapping_add(x >> 16) & 0x0000ffff0000ffff;
                x = x.wrapping_mul(10000).wrapping_add(x >> 32) & 0x00000000ffffffff;
                res = x;
                y ^= 0x3030303030303030;
                if (y & 0xf0f0f0f0f0f0f0f0) == 0 {
                    self.ptr = self.ptr.add(8);
                    y = y.wrapping_mul(10).wrapping_add(y >> 8) & 0x00ff00ff00ff00ff;
                    y = y.wrapping_mul(100).wrapping_add(y >> 16) & 0x0000ffff0000ffff;
                    y = y.wrapping_mul(10000).wrapping_add(y >> 32) & 0x00000000ffffffff;
                    res = res.wrapping_mul(100000000).wrapping_add(y);
                    let mut rem = ptr::read_unaligned(self.ptr as *const u32);
                    rem ^= 0x30303030;
                    if (rem & 0xf0f0f0f0) == 0 {
                        rem = rem.wrapping_mul(10).wrapping_add(rem >> 8) & 0x00ff00ff;
                        rem = rem.wrapping_mul(100).wrapping_add(rem >> 16) & 0x0000ffff;
                        res = res.wrapping_mul(10000).wrapping_add(rem as u64);
                        self.ptr = self.ptr.add(5);
                    } else if (rem & 0xf0f0f0) == 0 {
                        res = res.wrapping_mul(1000).wrapping_add(
                            ((rem & 0xff) as u64)
                                .wrapping_mul(100)
                                .wrapping_add((((rem.wrapping_mul(2561)) & 0xff0000) >> 16) as u64),
                        );
                        self.ptr = self.ptr.add(4);
                    } else if (rem & 0xf0f0) == 0 {
                        res = res.wrapping_mul(100).wrapping_add(
                            (((rem >> 8).wrapping_add(rem.wrapping_mul(10))) & 0xff) as u64,
                        );
                        self.ptr = self.ptr.add(3);
                    } else if (rem & 0xf0) == 0 {
                        res = res.wrapping_mul(10).wrapping_add((rem & 0x0000000f) as u64);
                        self.ptr = self.ptr.add(2);
                    } else {
                        self.ptr = self.ptr.add(1);
                    }
                } else {
                    let mut x = (y & 0xffffffff) as u32;
                    if (x & 0xf0f0f0f0) == 0 {
                        y >>= 32;
                        x = x.wrapping_mul(10).wrapping_add(x >> 8) & 0x00ff00ff;
                        x = x.wrapping_mul(100).wrapping_add(x >> 16) & 0x0000ffff;
                        res = res.wrapping_mul(10000).wrapping_add(x as u64);
                        self.ptr = self.ptr.add(4);
                    }
                    let mut x = (y & 0xffff) as u16;
                    if (x & 0xf0f0) == 0 {
                        y >>= 16;
                        x = x.wrapping_mul(10).wrapping_add(x >> 8) & 0x00ff;
                        res = res.wrapping_mul(100).wrapping_add(x as u64);
                        self.ptr = self.ptr.add(2);
                    }
                    let x = (y & 0xf0) == 0;
                    if x {
                        res = res.wrapping_mul(10).wrapping_add(y & 0xff);
                    }
                    self.ptr = self.ptr.add(x as usize + 1);
                }
            } else {
                res = self.fetch_ud8() as u64;
            }
            res
        }
    }

    #[cfg(target_arch = "x86_64")]
    /// # Safety
    /// The prefix must come from the current valid u64 token. If len is 16,
    /// the reader must have advanced by 16 digits without consuming the delimiter.
    #[inline(always)]
    unsafe fn finish_u64(&mut self, prefix: u64, len: usize) -> u64 {
        if len < 16 {
            return prefix;
        }
        // SAFETY: the token and padding cover the load and the delimiter advance.
        unsafe {
            let digits = self.ptr.cast::<u32>().read_unaligned() ^ 0x3030_3030;
            let flags = digits & 0xf0f0_f0f0;
            let (digits, len, scale) = if flags == 0 {
                (digits, 4, 10000)
            } else if flags & 0x00ff_ffff == 0 {
                (digits << 8, 3, 1000)
            } else {
                let len = flags.trailing_zeros() / 8;
                let digits = (u64::from(digits) << (32 - 8 * len)) as u32;
                (digits, len, DECIMAL_POWERS[len as usize])
            };
            let pairs = digits.wrapping_mul(10).wrapping_add(digits >> 8) & 0x00ff_00ff;
            let tail = pairs.wrapping_mul(100).wrapping_add(pairs >> 16) & 0xffff;
            self.ptr = self.ptr.add(len as usize + 1);
            prefix * u64::from(scale) + u64::from(tail)
        }
    }

    /// # Safety
    /// The next token must meet this reader's `u128` input requirements.
    #[inline]
    pub unsafe fn u128(&mut self) -> u128 {
        #[cfg(target_arch = "x86_64")]
        if is_x86_feature_detected!("avx2") {
            // SAFETY: AVX2 was detected above and the caller provides a valid token.
            return unsafe { self.read_u128_avx2() };
        }
        // SAFETY: the caller provides a delimited u128 token.
        unsafe { self.read_unsigned128::<false>() }
    }

    /// # Safety
    /// The caller must supply a valid u128 token and ensure AVX2 when `SIMD` is true.
    #[inline(always)]
    unsafe fn read_unsigned128<const SIMD: bool>(&mut self) -> u128 {
        // SAFETY: each prefix starts before or at the delimiter, with padding.
        unsafe {
            let (first, count) = self.read_decimal_prefix::<SIMD>();
            if count < 16 {
                return u128::from(first);
            }
            let (second, count) = self.read_decimal_prefix::<SIMD>();
            if count < 16 {
                let scale =
                    u64::from(DECIMAL_POWERS[count % 8]) * if count >= 8 { 100_000_000 } else { 1 };
                return u128::from(first) * u128::from(scale) + u128::from(second);
            }
            let digits = self.ptr.cast::<u64>().read_unaligned() ^ 0x3030_3030_3030_3030;
            let len = (digits & 0xf0f0_f0f0_f0f0_f0f0).trailing_zeros() / 8;
            let tail = digits.checked_shl(64 - 8 * len).unwrap_or(0);
            self.ptr = self.ptr.add(len as usize + 1);
            (u128::from(first) * 10_000_000_000_000_000 + u128::from(second))
                * u128::from(DECIMAL_POWERS[len as usize])
                + u128::from(decimal8(tail))
        }
    }

    #[cfg(target_arch = "x86_64")]
    /// # Safety
    /// The next token must meet the reader's u128 contract.
    #[target_feature(enable = "avx2")]
    unsafe fn read_u128_avx2(&mut self) -> u128 {
        // SAFETY: the token is valid and AVX2 is enabled here.
        unsafe { self.read_unsigned128::<true>() }
    }

    /// # Safety
    /// The input must meet the `read_decimal16` contract and AVX2 must be
    /// available when `SIMD` is true.
    #[inline(always)]
    unsafe fn read_decimal_prefix<const SIMD: bool>(&mut self) -> (u64, usize) {
        // SAFETY: the caller guarantees the input and AVX2 when selecting the SIMD reader.
        unsafe {
            #[cfg(target_arch = "x86_64")]
            if SIMD {
                return self.read_decimal16_avx2();
            }
            self.read_decimal16()
        }
    }

    /// # Safety
    /// The pointer must be at decimal digits or their delimiter, with 16 initialized
    /// padding bytes beyond it. Consumes the delimiter only if fewer than 16 digits remain.
    #[inline(always)]
    unsafe fn read_decimal16(&mut self) -> (u64, usize) {
        let mut value = 0u64;
        let mut p = self.ptr;
        // SAFETY: p advances only past full digit blocks or the final delimiter.
        // Each load starts at or before the delimiter, whose padding covers the load.
        unsafe {
            for i in [0, 8] {
                let digits = p.cast::<u64>().read_unaligned() ^ 0x3030_3030_3030_3030;
                let len = (digits & 0xf0f0_f0f0_f0f0_f0f0).trailing_zeros() / 8;
                if len < 8 {
                    let tail = digits.checked_shl(64 - 8 * len).unwrap_or(0);
                    self.ptr = p.add(len as usize + 1);
                    return (
                        value * u64::from(DECIMAL_POWERS[len as usize]) + u64::from(decimal8(tail)),
                        i + len as usize,
                    );
                }
                value = value * 100_000_000 + u64::from(decimal8(digits));
                p = p.add(8);
            }
        }
        self.ptr = p;
        (value, 16)
    }

    #[cfg(target_arch = "x86_64")]
    /// # Safety
    /// The pointer must meet the input and padding contract of `read_decimal16`.
    #[inline]
    #[target_feature(enable = "avx2")]
    unsafe fn read_decimal16_avx2(&mut self) -> (u64, usize) {
        use std::arch::x86_64::*;
        // SAFETY: the input and padding cover the 16-byte load.
        unsafe {
            let bytes = _mm_loadu_si128(self.ptr.cast());
            let digits = _mm_sub_epi8(bytes, _mm_set1_epi8(b'0' as i8));
            let separators = _mm_movemask_epi8(digits) as u32;
            if separators == 0 {
                self.ptr = self.ptr.add(16);
                (Self::parse_ud16(digits), 16)
            } else {
                let len = separators.trailing_zeros() as usize;
                let shuffle = _mm_loadu_si128(Self::SHUFFLE.as_ptr().add(len).cast());
                self.ptr = self.ptr.add(len + 1);
                (Self::parse_ud16(_mm_shuffle_epi8(digits, shuffle)), len)
            }
        }
    }

    // Loading at the digit count right-aligns the digits in a 16-byte lane.
    #[cfg(target_arch = "x86_64")]
    const SHUFFLE: [u8; 32] = const {
        let mut table = [128; 32];
        let mut i = 16;
        while i < 32 {
            table[i] = (i - 16) as u8;
            i += 1;
        }
        table
    };

    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2")]
    #[inline]
    fn parse_ud16(digits: std::arch::x86_64::__m128i) -> u64 {
        use std::arch::x86_64::*;
        let pairs = _mm_maddubs_epi16(digits, _mm_set1_epi16(0x010a));
        let quads = _mm_madd_epi16(pairs, _mm_set1_epi32(0x00010064));
        let octets = _mm_add_epi64(
            _mm_mul_epu32(quads, _mm_set1_epi64x(10000)),
            _mm_srli_epi64::<32>(quads),
        );
        (_mm_cvtsi128_si64(octets) as u64) * 100000000
            + (_mm_cvtsi128_si64(_mm_srli_si128::<8>(octets)) as u64)
    }
    #[inline]
    pub unsafe fn usize(&mut self) -> usize {
        unsafe { self.u64() as usize }
    }

    impl_read_signed!(i8 => u8, i16 => u16, i32 => u32, i64 => u64, i128 => u128);

    #[inline]
    pub unsafe fn isize(&mut self) -> isize {
        unsafe { self.i64() as isize }
    }

    #[inline]
    pub unsafe fn byte(&mut self) -> u8 {
        unsafe {
            let c = *self.ptr;
            self.ptr = self.ptr.add(2);
            c
        }
    }

    /// # Safety
    /// The next field must end at an ASCII whitespace delimiter. The returned
    /// slice may only be used while the input allocation remains valid and unchanged.
    #[inline]
    pub unsafe fn bytes<'a>(&mut self) -> &'a [u8] {
        let start = self.ptr;
        // SAFETY: the delimited field and its 16 bytes of padding belong to the input.
        unsafe {
            let mut p = start;
            let end = 'token: {
                #[cfg(target_arch = "x86_64")]
                {
                    // x86_64 guarantees SSE2, including before runtime ISA selection.
                    for _ in 0..2 {
                        if let Some(i) = short_whitespace16(p) {
                            break 'token p.add(i);
                        }
                        p = p.add(16);
                    }
                    let len = self.end.offset_from(p).max(0) as usize;
                    let (offset, found) = token_prefix_simd(std::slice::from_raw_parts(p, len));
                    p = p.add(offset);
                    if found {
                        break 'token p;
                    }
                }
                loop {
                    let word = p.cast::<u64>().read_unaligned();
                    if let Some(i) = first_whitespace(word) {
                        break 'token p.add(i);
                    }
                    p = p.add(8);
                }
            };
            self.ptr = end.add(1);
            std::slice::from_raw_parts(start, end.offset_from(start) as usize)
        }
    }

    #[inline]
    pub unsafe fn parse<T>(&mut self) -> T
    where
        T: FromStr,
    {
        unsafe {
            let s = std::str::from_utf8_unchecked(self.bytes());
            s.parse().ok().unwrap()
        }
    }
}

/// Buffered token reader with the same token requirements as [`FastInput`].
/// Tokens may span reads and borrowed tokens remain valid until the next scan.
pub struct BufferedInput<R> {
    reader: R,
    buffer: Vec<u8>,
    input: FastInput<'static>,
    filled: usize,
    eof: bool,
}

impl<R: Read> BufferedInput<R> {
    /// # Safety
    /// Every scan must satisfy [`FastInput`]'s token requirements, including UTF-8.
    pub unsafe fn new(reader: R) -> Self {
        let buffer = vec![b' '; (1 << 16) + 16];
        let input = FastInput {
            ptr: buffer.as_ptr(),
            end: buffer.as_ptr(),
            _marker: PhantomData,
        };
        Self {
            reader,
            buffer,
            input,
            filled: 0,
            eof: false,
        }
    }

    #[cold]
    fn refill(&mut self) -> bool {
        if self.eof {
            return false;
        }
        let position = unsafe { self.input.ptr.offset_from(self.buffer.as_ptr()) as usize };
        self.buffer.copy_within(position..self.filled, 0);
        self.filled -= position;
        self.input = FastInput {
            ptr: self.buffer.as_ptr(),
            end: self.buffer.as_ptr(),
            _marker: PhantomData,
        };
        loop {
            if self.filled == self.buffer.len() - 16 {
                self.buffer.resize(2 * self.filled + 16, b' ');
                self.input = FastInput {
                    ptr: self.buffer.as_ptr(),
                    end: self.buffer.as_ptr(),
                    _marker: PhantomData,
                };
            }
            let end = self.buffer.len() - 16;
            let start = self.filled;
            match self.reader.read(&mut self.buffer[self.filled..end]) {
                Ok(0) => {
                    self.eof = true;
                    if self.filled != 0 {
                        self.buffer[self.filled] = b' ';
                        self.filled += 1;
                    }
                }
                Ok(n) => self.filled += n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(e) => panic!("io error: {e}"),
            }
            let (prefix, chunks) = self.buffer[start..self.filled].as_rchunks();
            let end = prefix.len()
                + 8 * chunks
                    .iter()
                    .rposition(|&chunk| low_byte_mask(u64::from_le_bytes(chunk)) != 0)
                    .map_or(0, |i| i + 1);
            if let Some(end) = self.buffer[start..start + end]
                .iter()
                .rposition(u8::is_ascii_whitespace)
            {
                self.buffer[self.filled..self.filled + 16].fill(b' ');
                self.input = FastInput {
                    ptr: self.buffer.as_ptr(),
                    end: unsafe { self.buffer.as_ptr().add(start + end + 1) },
                    _marker: PhantomData,
                };
                return true;
            }
            if self.eof {
                self.input = FastInput {
                    ptr: self.buffer.as_ptr(),
                    end: self.buffer.as_ptr(),
                    _marker: PhantomData,
                };
                return false;
            }
        }
    }
}

macro_rules! impl_buffered_scan_integer {
    ($($ty:ty, $read:ident, $method:ident);* $(;)?) => {$(
        #[inline]
        fn $read(&mut self) -> Option<$ty> {
            if self.input.ptr >= self.input.end && !self.refill() {
                return None;
            }
            Some(unsafe { self.input.$method() })
        }
    )*};
}

impl<R: Read> ScanSource for BufferedInput<R> {
    #[inline]
    fn skip_whitespace(&mut self) {
        loop {
            self.input.skip_whitespace();
            if self.input.ptr < self.input.end || !self.refill() {
                break;
            }
        }
    }

    #[inline]
    fn next_token(&mut self) -> Option<&str> {
        if self.input.ptr >= self.input.end && !self.refill() {
            return None;
        }
        Some(unsafe { std::str::from_utf8_unchecked(self.input.bytes()) })
    }

    impl_buffered_scan_integer!(
        u8, read_u8, u8;
        u16, read_u16, u16;
        u32, read_u32, u32;
        u64, read_u64, u64;
        u128, read_u128, u128;
        usize, read_usize, usize;
        i8, read_i8, i8;
        i16, read_i16, i16;
        i32, read_i32, i32;
        i64, read_i64, i64;
        i128, read_i128, i128;
        isize, read_isize, isize;
    );
}

static DIGIT4: [[u8; 4]; 10000] = const {
    let mut arr = [[b' '; 4]; 10000];
    let mut i = 0;
    while i < 10000 {
        let mut x = i;
        let mut j = 4;
        while j > 0 {
            j -= 1;
            arr[i][j] = b'0' + (x % 10) as u8;
            x /= 10;
        }
        i += 1;
    }
    arr
};

// The top two bits store the digit count minus one; the rest holds little-endian ASCII.
static DIGIT4_TRIMMED: [u32; 10000] = const {
    let mut arr = [0; 10000];
    let mut i = 0;
    while i < 10000 {
        let off = (i < 10) as usize + (i < 100) as usize + (i < 1000) as usize;
        arr[i] = (u32::from_le_bytes(DIGIT4[i]) >> (8 * off)) | (((3 - off) as u32) << 30);
        i += 1;
    }
    arr
};

#[cfg(target_arch = "x86_64")]
macro_rules! decimal_word_parts {
    (
        $name:ident, $vector:ident, $shift:ty, $features:literal;
        $set64:ident, $set32:ident, $set16:ident, $set8:ident,
        $add32:ident, $sub32:ident, $sub64:ident, $sub16:ident,
        $mul32:ident, $mul16:ident, $mulhi16:ident, $mul64:ident,
        $shl32:ident, $shl16:ident, $shl64:ident, $shr64:ident,
        $unpacklo:ident, $unpackhi:ident, $or:ident, $xor:ident,
        $hundreds:expr, $blend32:expr, $blend8:expr, $trim_tail:expr
    ) => {
        #[inline]
        #[target_feature(enable = $features)]
        fn $name<const PADDED: bool>(
            values: std::arch::x86_64::$vector,
        ) -> [std::arch::x86_64::$vector; 3] {
            use std::arch::x86_64::*;

            #[inline]
            #[target_feature(enable = $features)]
            fn divide<const MAGIC: i64, const SHIFT: $shift>(v: $vector) -> $vector {
                let m = $set64(MAGIC);
                let even = $shr64::<SHIFT>($mul64(v, m));
                let odd = $shr64::<SHIFT>($mul64($shr64::<32>(v), m));
                ($blend32)(even, $shl64::<32>(odd))
            }

            #[inline]
            #[target_feature(enable = $features)]
            fn two_digits(v: $vector) -> $vector {
                let tens = $mulhi16(v, $set16(6554));
                $sub16($shl16::<8>(v), $mul16(tens, $set16(2559)))
            }

            let high = divide::<1374389535, 37>(values); // values / 100
            let top = divide::<1125899907, 50>(values); // values / 1_000_000
            // Base 10_000 groups of values / 100 in adjacent u16 lanes.
            let halves = $add32($shl32::<16>(high), $mul32(top, $set32(1 - 10000 * 65536)));
            let hundreds = ($hundreds)(halves);
            let rest = $sub16(halves, $mul16(hundreds, $set16(100)));
            let ascii = |groups| {
                let digits = two_digits(groups);
                let ascii = $or(digits, $set8(b'0' as i8));
                if PADDED {
                    // Subtracting one propagates through every leading zero byte.
                    let leading = $xor(digits, $sub64(digits, $set64(1)));
                    ($blend8)(ascii, $set8(b' ' as i8), leading)
                } else {
                    ascii
                }
            };
            let remainder = $sub32(values, $mul32(high, $set32(100)));
            let tail = $or(two_digits(remainder), $set32(0x203030));
            let tail = if PADDED {
                ($trim_tail)(values, tail)
            } else {
                tail
            };
            [
                ascii($unpacklo(hundreds, rest)),
                ascii($unpackhi(hundreds, rest)),
                tail,
            ]
        }
    };
}

#[cfg(target_arch = "x86_64")]
decimal_word_parts!(
    decimal_word_parts_avx2, __m256i, i32, "avx2";
    _mm256_set1_epi64x, _mm256_set1_epi32, _mm256_set1_epi16, _mm256_set1_epi8,
    _mm256_add_epi32, _mm256_sub_epi32, _mm256_sub_epi64, _mm256_sub_epi16,
    _mm256_mullo_epi32, _mm256_mullo_epi16, _mm256_mulhi_epu16, _mm256_mul_epu32,
    _mm256_slli_epi32, _mm256_slli_epi16, _mm256_slli_epi64, _mm256_srli_epi64,
    _mm256_unpacklo_epi16, _mm256_unpackhi_epi16, _mm256_or_si256, _mm256_xor_si256,
    |halves: __m256i| {
        // SAFETY: AVX2 is enabled and vpmulhuw only uses the given registers.
        // Keep the narrow multiply on toolchains that widen it around the shift.
        let high: __m256i;
        unsafe {
            std::arch::asm!(
                "vpmulhuw {high}, {halves}, {magic}",
                high = lateout(ymm_reg) high,
                halves = in(ymm_reg) halves,
                magic = in(ymm_reg) _mm256_set1_epi16(5243),
                options(pure, nomem, nostack, preserves_flags),
            );
        }
        _mm256_srli_epi16::<3>(high)
    },
    _mm256_blend_epi32::<170>, _mm256_blendv_epi8,
    |values, tail| {
        let tiny = _mm256_cmpeq_epi32(_mm256_min_epu32(values, _mm256_set1_epi32(9)), values);
        _mm256_sub_epi32(tail, _mm256_and_si256(tiny, _mm256_set1_epi32(16)))
    }
);

#[cfg(target_arch = "x86_64")]
decimal_word_parts!(
    decimal_word_parts_avx512, __m512i, u32, "avx512f,avx512bw,avx512vbmi";
    _mm512_set1_epi64, _mm512_set1_epi32, _mm512_set1_epi16, _mm512_set1_epi8,
    _mm512_add_epi32, _mm512_sub_epi32, _mm512_sub_epi64, _mm512_sub_epi16,
    _mm512_mullo_epi32, _mm512_mullo_epi16, _mm512_mulhi_epu16, _mm512_mul_epu32,
    _mm512_slli_epi32, _mm512_slli_epi16, _mm512_slli_epi64, _mm512_srli_epi64,
    _mm512_unpacklo_epi16, _mm512_unpackhi_epi16, _mm512_or_si512, _mm512_xor_si512,
    |halves| _mm512_srli_epi16::<3>(_mm512_mulhi_epu16(halves, _mm512_set1_epi16(5243))),
    |even, odd| _mm512_mask_blend_epi32(0xaaaa, even, odd),
    |ascii, space, leading| _mm512_mask_blend_epi8(_mm512_movepi8_mask(leading), ascii, space),
    |values, tail| {
        let tiny = _mm512_cmplt_epu32_mask(values, _mm512_set1_epi32(10));
        _mm512_mask_sub_epi32(tail, tiny, tail, _mm512_set1_epi32(16))
    }
);

pub struct FastOutput<W>
where
    W: Write,
{
    buf: Box<[std::mem::MaybeUninit<u8>]>,
    pos: usize,
    inner: W,
}

macro_rules! impl_write_signed {
    ($($(#[$attr:meta])* $signed:ident, $unsigned:ident, $write:ident, $capacity:literal);* $(;)?) => {$(
        $(#[$attr])*
        pub fn $signed(&mut self, value: $signed) {
            if value < 0 {
                self.ensure_capacity($capacity + 1);
                // SAFETY: the reservation covers the minus sign and the unsigned magnitude.
                unsafe {
                    self.write_byte_unchecked(b'-');
                    self.$write(value.unsigned_abs());
                }
            } else {
                self.$unsigned(value as $unsigned);
            }
        }
    )*};
}

impl FastOutput<File> {
    pub fn stdout() -> Self {
        let mut stdout = stdout().lock();
        stdout.flush().unwrap();
        Self::new(File::from(stdout.as_fd().try_clone_to_owned().unwrap()))
    }
}

impl<W> Drop for FastOutput<W>
where
    W: Write,
{
    fn drop(&mut self) {
        let _ = self.write_buffered();
    }
}

impl<W> FastOutput<W>
where
    W: Write,
{
    pub fn new(writer: W) -> Self {
        Self::with_capacity(1 << 18, writer)
    }

    pub fn with_capacity(capacity: usize, writer: W) -> Self {
        FastOutput {
            buf: Box::<[u8]>::new_uninit_slice(capacity.max(32)),
            pos: 0,
            inner: writer,
        }
    }

    pub fn flush(&mut self) {
        self.flush_buf();
        self.inner.flush().unwrap();
    }

    fn write_buffered(&mut self) -> std::io::Result<()> {
        // Each output operation initializes its bytes before advancing pos.
        let bytes = unsafe { std::slice::from_raw_parts(self.buf.as_ptr().cast(), self.pos) };
        self.inner.write_all(bytes)
    }

    #[cold]
    fn flush_buf(&mut self) {
        if self.pos != 0 {
            self.write_buffered().unwrap();
            self.pos = 0;
        }
    }

    #[inline]
    fn ensure_capacity(&mut self, capacity: usize) {
        if self.buf.len() - self.pos < capacity {
            self.flush_buf();
        }
    }

    #[inline]
    unsafe fn write_byte_unchecked(&mut self, byte: u8) {
        unsafe {
            self.buf.get_unchecked_mut(self.pos).write(byte);
        }
        self.pos += 1;
    }

    #[inline]
    unsafe fn write_digit4_unchecked(&mut self, x: usize) {
        debug_assert!(x < 10000);
        unsafe {
            ptr::write_unaligned(
                self.buf.as_mut_ptr().add(self.pos) as *mut u32,
                ptr::read_unaligned((DIGIT4.as_ptr() as *const u8).add(4 * x) as *const u32),
            );
        }
        self.pos += 4;
    }

    #[inline]
    unsafe fn write_digit4_trimmed_unchecked(&mut self, x: usize) {
        unsafe {
            let word = *DIGIT4_TRIMMED.get_unchecked(x);
            ptr::write_unaligned(
                self.buf.as_mut_ptr().add(self.pos).cast::<u32>(),
                (word & 0x3fffffff).to_le(),
            );
            self.pos += (word >> 30) as usize + 1;
        }
    }

    #[inline]
    unsafe fn write_u8_unchecked(&mut self, x: u8) {
        let off = (x < 10) as usize + (x < 100) as usize + 1;
        unsafe {
            ptr::write_unaligned(
                self.buf.as_mut_ptr().add(self.pos) as *mut u32,
                ptr::read_unaligned(
                    (DIGIT4.as_ptr() as *const u8).add(4 * x as usize + off) as *const u32
                ),
            );
        }
        self.pos += 4 - off;
    }

    #[inline]
    unsafe fn write_u16_unchecked(&mut self, x: u16) {
        unsafe {
            if x >= 10000 {
                self.write_digit4_trimmed_unchecked((x / 10000) as usize);
                self.write_digit4_unchecked((x % 10000) as usize);
            } else {
                self.write_digit4_trimmed_unchecked(x as usize);
            }
        }
    }

    #[inline]
    unsafe fn write_u32_unchecked(&mut self, x: u32) {
        unsafe {
            if x >= 1_0000_0000 {
                let b = x / 10000;
                let a = x / 100000000;
                self.write_u8_unchecked(a as u8);
                self.write_digit4_unchecked((b - a * 10000) as usize);
                self.write_digit4_unchecked((x % 10000) as usize);
            } else if x >= 10000 {
                self.write_digit4_trimmed_unchecked((x / 10000) as usize);
                self.write_digit4_unchecked((x % 10000) as usize);
            } else {
                self.write_digit4_trimmed_unchecked(x as usize);
            }
        }
    }

    #[inline(always)]
    unsafe fn write_u64_unchecked(&mut self, x: u64) {
        unsafe {
            if x < 10000 {
                self.write_digit4_trimmed_unchecked(x as usize);
                return;
            }
            if x >= 1_0000_0000_0000_0000 {
                let d = x / 10000;
                let c = x / 100000000;
                let b = x / 1000000000000;
                let a = x / 10000000000000000;
                self.write_digit4_trimmed_unchecked(a as usize);
                self.write_digit4_unchecked((b - a * 10000) as usize);
                self.write_digit4_unchecked((c - b * 10000) as usize);
                self.write_digit4_unchecked((d - c * 10000) as usize);
                self.write_digit4_unchecked((x % 10000) as usize);
            } else if x >= 1_0000_0000_0000 {
                let c = x / 10000;
                let b = x / 100000000;
                let a = x / 1000000000000;
                self.write_digit4_trimmed_unchecked(a as usize);
                self.write_digit4_unchecked((b - a * 10000) as usize);
                self.write_digit4_unchecked((c - b * 10000) as usize);
                self.write_digit4_unchecked((x % 10000) as usize);
            } else if x >= 1_0000_0000 {
                let b = x / 10000;
                let a = x / 100000000;
                self.write_digit4_trimmed_unchecked(a as usize);
                self.write_digit4_unchecked((b - a * 10000) as usize);
                self.write_digit4_unchecked((x % 10000) as usize);
            } else {
                self.write_digit4_trimmed_unchecked((x / 10000) as usize);
                self.write_digit4_unchecked((x % 10000) as usize);
            }
        }
    }

    #[inline]
    pub fn u8(&mut self, x: u8) {
        self.ensure_capacity(4);
        unsafe { self.write_u8_unchecked(x) }
    }

    #[inline]
    pub fn u16(&mut self, x: u16) {
        self.ensure_capacity(5);
        unsafe { self.write_u16_unchecked(x) }
    }

    #[inline]
    pub fn u32(&mut self, x: u32) {
        self.ensure_capacity(10);
        unsafe { self.write_u32_unchecked(x) }
    }

    /// Writes whitespace-delimited values with a space after the last value.
    pub fn words<T: FastPrint>(&mut self, values: &[T]) {
        T::fast_print_words(values, self);
    }

    /// Writes the same format as `words` using bounded temporary storage.
    pub fn words_iter<T: FastPrint>(&mut self, values: impl IntoIterator<Item = T>) {
        let mut values = values.into_iter();
        let upper = values.size_hint().1;
        if self.buf.len() < 2 * 21 || upper.is_some_and(|n| n < 32) {
            for value in values {
                value.fast_print(self);
                self.byte(b' ');
            }
            return;
        }
        let limit = (4096 / size_of::<T>().max(1)).max(1);
        let capacity = upper.unwrap_or(64).min(limit);
        let mut batch = Vec::with_capacity(capacity);
        batch.extend(values.by_ref().take(limit));
        while batch.len() == limit {
            self.words(&batch);
            batch.clear();
            batch.extend(values.by_ref().take(limit));
        }
        self.words(&batch);
    }

    /// Writes a length-prefixed row. The caller supplies the row terminator.
    #[inline]
    pub fn sized_words<T: FastPrint>(&mut self, values: &[T]) {
        if let [value] = values {
            self.bytes(b"1 ");
            value.fast_print(self);
        } else {
            self.usize(values.len());
            if !values.is_empty() {
                self.byte(b' ');
                self.words(values);
            }
        }
    }

    /// Writes whitespace-delimited decimal integers, with a space after each value.
    pub fn words_u32(&mut self, values: &[u32]) {
        self.integer_words::<false>(values);
    }

    pub fn words_i32(&mut self, values: &[i32]) {
        // The integer types have the same size and alignment and every bit pattern is valid.
        let bits = unsafe { std::slice::from_raw_parts(values.as_ptr().cast(), values.len()) };
        self.integer_words::<true>(bits);
    }

    pub fn words_u64(&mut self, values: &[u64]) {
        self.wide_words(values, |x| x);
    }

    pub fn words_usize(&mut self, values: &[usize]) {
        self.wide_words(values, |x| x as u64);
    }

    fn wide_words<T: Copy>(&mut self, values: &[T], widen: impl Fn(T) -> u64) {
        let capacity = (self.buf.len() / 21).min(1024);
        if capacity == 1 {
            for &value in values {
                self.u64(widen(value));
                self.byte(b' ');
            }
            return;
        }
        for chunk in values.chunks(capacity) {
            if chunk.len() >= 32 && chunk.iter().all(|&v| u32::try_from(widen(v)).is_ok()) {
                let mut narrow = [0u32; 1024];
                for (slot, &value) in narrow.iter_mut().zip(chunk) {
                    *slot = widen(value) as u32;
                }
                self.words_u32(&narrow[..chunk.len()]);
            } else {
                self.ensure_capacity(21 * chunk.len());
                for &value in chunk {
                    unsafe {
                        self.write_u64_unchecked(widen(value));
                        self.write_byte_unchecked(b' ');
                    }
                }
            }
        }
    }

    #[inline(never)]
    fn integer_words<const SIGNED: bool>(&mut self, values: &[u32]) {
        #[cfg(target_arch = "x86_64")]
        if self.buf.len() >= 92 && is_x86_feature_detected!("avx2") {
            let avx512 = values.len() >= 32
                && self.buf.len() >= 16 * 12
                && is_x86_feature_detected!("avx512f")
                && is_x86_feature_detected!("avx512bw")
                && is_x86_feature_detected!("avx512vbmi");
            for group in values.chunks(1024) {
                if group.len() < 8 {
                    self.scalar_word_chunks::<SIGNED>(group);
                    continue;
                }
                #[inline]
                #[target_feature(enable = "avx2")]
                fn extrema(values: &[u32]) -> (u32, u32) {
                    values
                        .iter()
                        .fold((u32::MAX, 0u32), |(lo, hi), &v| (lo.min(v), hi.max(v)))
                }
                // SAFETY: the enclosing branch detected AVX2.
                let (min, max) = unsafe { extrema(group) };
                macro_rules! words {
                    ($width:expr, $padded:literal) => {{
                        // SAFETY: the values fit the field width and both dispatch
                        // conditions ensure enough buffer space and CPU features.
                        unsafe {
                            if avx512 && group.len() >= 32 {
                                let written =
                                    self.integer_words_avx512::<{ $width }, $padded>(group);
                                let tail = &group[written..];
                                if tail.len() >= 8 {
                                    written
                                        + self.integer_words_avx2::<{ $width }, $padded>(
                                            tail,
                                            min == 0,
                                        )
                                } else {
                                    written
                                }
                            } else {
                                self.integer_words_avx2::<{ $width }, $padded>(group, min == 0)
                            }
                        }
                    }};
                }
                let written = if SIGNED && max > i32::MAX as u32 {
                    if self.buf.len() >= 96 {
                        words!(12, true)
                    } else {
                        0
                    }
                } else if max < 10 {
                    self.single_digit_words(group);
                    continue;
                } else {
                    macro_rules! digits {
                        ($($width:literal => $power:literal),+) => {
                            match max.ilog10() {
                                $($width => if min >= $power {
                                    words!($width + 2, false)
                                } else {
                                    words!($width + 2, true)
                                },)+
                                _ => unreachable!(),
                            }
                        };
                    }
                    digits!(1 => 10, 2 => 100, 3 => 1000, 4 => 10000, 5 => 100000, 6 => 1000000, 7 => 10000000, 8 => 100000000, 9 => 1000000000)
                };
                self.scalar_word_chunks::<SIGNED>(&group[written..]);
            }
            return;
        }
        self.scalar_word_chunks::<SIGNED>(values);
    }

    #[cfg(target_arch = "x86_64")]
    fn single_digit_words(&mut self, values: &[u32]) {
        for chunk in values.chunks(self.buf.len() / 2) {
            self.ensure_capacity(2 * chunk.len());
            let dst = &mut self.buf[self.pos..self.pos + 2 * chunk.len()];
            for ([digit, space], &x) in dst.as_chunks_mut::<2>().0.iter_mut().zip(chunk) {
                digit.write(b'0' + x as u8);
                space.write(b' ');
            }
            self.pos += dst.len();
        }
    }

    fn scalar_word_chunks<const SIGNED: bool>(&mut self, values: &[u32]) {
        let width = if SIGNED { 12 } else { 11 };
        for chunk in values.chunks(self.buf.len() / width) {
            self.ensure_capacity(width * chunk.len());
            for &value in chunk {
                unsafe {
                    if SIGNED {
                        self.buf.get_unchecked_mut(self.pos).write(b'-');
                        self.pos += usize::from((value as i32) < 0);
                        self.write_u32_unchecked((value as i32).unsigned_abs());
                    } else {
                        self.write_u32_unchecked(value);
                    }
                    self.write_byte_unchecked(b' ');
                }
            }
        }
    }

    #[cfg(target_arch = "x86_64")]
    /// # Safety
    /// `BYTES` must be in 3..=12 and the buffer must hold at least sixteen
    /// fields of that width. The values must fit, with exact width when unpadded.
    #[target_feature(enable = "avx512f,avx512bw,avx512vbmi")]
    unsafe fn integer_words_avx512<const BYTES: usize, const PADDED: bool>(
        &mut self,
        values: &[u32],
    ) -> usize {
        use std::arch::x86_64::*;

        const fn positions<const BYTES: usize>(block: usize, source: usize) -> [u8; 64] {
            let mut indices = [0; 64];
            let mut i = 0;
            while i < 64 {
                let pos = 64 * block + i;
                let value = pos / BYTES;
                let lane = value / 4 * 16;
                let field = value % 4;
                let offset = pos % BYTES;
                let digit = if BYTES == 12 && offset == 0 {
                    10
                } else {
                    offset + 11 - BYTES
                };
                let index = match source {
                    0 => lane + field % 2 * 8 + digit % 8 + 64 * (field / 2),
                    1 if digit < 8 => i,
                    1 => 64 + lane + field * 4 + digit - 8,
                    _ => 4 * value + 3,
                };
                indices[i] = (index & 127) as u8;
                i += 1;
            }
            indices
        }

        #[inline]
        #[target_feature(enable = "avx512f,avx512bw,avx512vbmi")]
        fn pack<const BYTES: usize, const BLOCK: usize>(
            lo: __m512i,
            hi: __m512i,
            tail: __m512i,
        ) -> __m512i {
            // SAFETY: the shuffle indices have the same size as the register.
            let head = unsafe {
                std::mem::transmute::<[u8; 64], __m512i>(const { positions::<BYTES>(BLOCK, 0) })
            };
            // SAFETY: the shuffle indices have the same size as the register.
            let rest = unsafe {
                std::mem::transmute::<[u8; 64], __m512i>(const { positions::<BYTES>(BLOCK, 1) })
            };
            _mm512_permutex2var_epi8(_mm512_permutex2var_epi8(lo, head, hi), rest, tail)
        }

        #[inline]
        #[target_feature(enable = "avx512f,avx512bw,avx512vbmi")]
        fn put_sign<const BLOCK: usize>(
            words: __m512i,
            bits: __m512i,
            digits: u64,
            next: u64,
        ) -> __m512i {
            // SAFETY: the indices have the same size as the register and refer to sign bytes.
            let indices = unsafe {
                std::mem::transmute::<[u8; 64], __m512i>(const { positions::<12>(BLOCK, 2) })
            };
            let negative = _mm512_movepi8_mask(_mm512_permutexvar_epi8(indices, bits));
            let leading = ((digits >> 1) | (next << 63)) & !digits;
            _mm512_mask_set1_epi8(words, leading & negative, b'-' as i8)
        }

        let (blocks, tail_values) = values.as_chunks::<16>();
        let stride = 16 * BYTES;
        for blocks in blocks.chunks(self.buf.len() / stride) {
            self.ensure_capacity(blocks.len() * stride);
            for block in blocks {
                // SAFETY: the source has 16 initialized words and the batch reserved
                // enough bytes for all full and partial stores.
                unsafe {
                    let bits = _mm512_loadu_si512(block.as_ptr().cast());
                    let magnitudes = if BYTES == 12 {
                        _mm512_abs_epi32(bits)
                    } else {
                        bits
                    };
                    let [lo, hi, tail] = decimal_word_parts_avx512::<PADDED>(magnitudes);
                    let mut first = pack::<BYTES, 0>(lo, hi, tail);
                    let mut second = pack::<BYTES, 1>(lo, hi, tail);
                    let mut third = pack::<BYTES, 2>(lo, hi, tail);
                    if BYTES == 12 {
                        let space = _mm512_set1_epi8(b' ' as i8);
                        let a = _mm512_cmpgt_epu8_mask(first, space);
                        let b = _mm512_cmpgt_epu8_mask(second, space);
                        let c = _mm512_cmpgt_epu8_mask(third, space);
                        first = put_sign::<0>(first, bits, a, b);
                        second = put_sign::<1>(second, bits, b, c);
                        third = put_sign::<2>(third, bits, c, 0);
                    }
                    let dst = self.buf.as_mut_ptr().add(self.pos).cast::<u8>();
                    for (offset, words) in [first, second, third].into_iter().enumerate() {
                        let offset = offset * 64;
                        if offset + 64 <= stride {
                            _mm512_storeu_si512(dst.add(offset).cast(), words);
                        } else if offset < stride {
                            _mm512_mask_storeu_epi8(
                                dst.add(offset).cast(),
                                (1 << (stride - offset)) - 1,
                                words,
                            );
                        }
                    }
                    self.pos += stride;
                }
            }
        }
        values.len() - tail_values.len()
    }

    #[cfg(target_arch = "x86_64")]
    /// # Safety
    /// `BYTES` must be in 3..=12 and the buffer must hold `8 * BYTES` bytes plus
    /// `(4 * BYTES).next_multiple_of(16) - 4 * BYTES` bytes of store padding.
    /// The values must fit the chosen field width, with exact width when unpadded.
    #[target_feature(enable = "avx2")]
    unsafe fn integer_words_avx2<const BYTES: usize, const PADDED: bool>(
        &mut self,
        values: &[u32],
        has_zero: bool,
    ) -> usize {
        use std::arch::x86_64::*;
        /// # Safety
        /// `p` must point to eight initialized u32 words.
        #[inline]
        #[target_feature(enable = "avx2")]
        unsafe fn fields<const BYTES: usize, const PADDED: bool>(p: *const u32) -> [__m256i; 4] {
            // SAFETY: the caller guarantees an initialized eight-word block.
            let bits = unsafe { _mm256_loadu_si256(p.cast()) };
            let signs = _mm256_srai_epi32::<31>(bits);
            let values = if BYTES == 12 {
                _mm256_abs_epi32(bits)
            } else {
                bits
            };
            let [lo, hi, tail] = decimal_word_parts_avx2::<PADDED>(values);
            [lo, hi, tail, signs]
        }
        const fn mask<const BYTES: usize>(chunk: usize, source: usize) -> [u8; 32] {
            // Each lane emits four fields from two digit vectors and one tail vector.
            let mut mask = [128; 32];
            let mut i = 0;
            while i < 32 {
                let pos = chunk * 16 + i % 16;
                let field = pos / BYTES;
                let offset = pos % BYTES;
                // A signed field has one extra space before its ten magnitude digits.
                let digit = if BYTES == 12 && offset == 0 {
                    10
                } else {
                    offset + 11 - BYTES
                };
                if field < 4 && (if digit < 8 { field / 2 } else { 2 }) == source {
                    mask[i] = (if digit < 8 {
                        field % 2 * 8 + digit
                    } else {
                        field * 4 + digit - 8
                    }) as u8;
                }
                i += 1;
            }
            mask
        }
        #[inline]
        #[target_feature(enable = "avx2")]
        fn shuffle<const BYTES: usize, const C: usize, const S: usize>(v: __m256i) -> __m256i {
            // SAFETY: all 32 bytes of the index vector are initialized.
            let indices =
                unsafe { std::mem::transmute::<[u8; 32], __m256i>(const { mask::<BYTES>(C, S) }) };
            _mm256_shuffle_epi8(v, indices)
        }
        /// # Safety
        /// `p` must be writable for `8 * BYTES` bytes plus the high lane's store padding.
        #[inline]
        #[target_feature(enable = "avx2")]
        unsafe fn store8<const BYTES: usize>(p: *mut u8, [lo, hi, tail, signs]: [__m256i; 4]) {
            // SAFETY: the caller provides space for all lanes and any partial store.
            unsafe {
                macro_rules! chunk {
                    ($n:literal) => {
                        _mm256_or_si256(
                            _mm256_or_si256(
                                shuffle::<BYTES, $n, 0>(lo),
                                shuffle::<BYTES, $n, 1>(hi),
                            ),
                            shuffle::<BYTES, $n, 2>(tail),
                        )
                    };
                }
                let mut chunks = [chunk!(0), chunk!(1), chunk!(2)];
                if BYTES == 12 {
                    const fn sign_mask(chunk: usize) -> [u8; 32] {
                        let mut mask = [0; 32];
                        let mut i = 0;
                        while i < 32 {
                            mask[i] = ((chunk * 16 + i % 16) / 12 * 4) as u8;
                            i += 1;
                        }
                        mask
                    }
                    const MASKS: [[u8; 32]; 3] = [sign_mask(0), sign_mask(1), sign_mask(2)];
                    // Replace the last leading space before a negative magnitude.
                    let magnitude = chunks;
                    let space = _mm256_set1_epi8(b' ' as i8);
                    for (i, chunk) in chunks.iter_mut().enumerate() {
                        let following = magnitude
                            .get(i + 1)
                            .copied()
                            .unwrap_or_else(|| _mm256_setzero_si256());
                        let next = _mm256_alignr_epi8::<1>(following, magnitude[i]);
                        let first = _mm256_and_si256(
                            _mm256_cmpeq_epi8(*chunk, space),
                            _mm256_cmpgt_epi8(next, space),
                        );
                        let negative = _mm256_shuffle_epi8(
                            signs,
                            _mm256_loadu_si256(MASKS[i].as_ptr().cast()),
                        );
                        *chunk = _mm256_blendv_epi8(
                            *chunk,
                            _mm256_set1_epi8(b'-' as i8),
                            _mm256_and_si256(first, negative),
                        );
                    }
                }
                let chunks = &chunks[..(4 * BYTES).div_ceil(16)];
                let half = 4 * BYTES;
                // Write high lanes first because their full-width stores overlap the low lanes.
                if half >= 16 {
                    for (i, &chunk) in chunks.iter().enumerate().rev() {
                        _mm256_storeu_si256(p.add(half - 16 + 16 * i).cast(), chunk);
                    }
                } else {
                    _mm_storeu_si128(p.add(half).cast(), _mm256_extracti128_si256::<1>(chunks[0]));
                }
                for (i, &chunk) in chunks.iter().enumerate() {
                    let low = _mm256_castsi256_si128(chunk);
                    ptr::copy_nonoverlapping(
                        (&raw const low).cast::<u8>(),
                        p.add(16 * i),
                        (half - 16 * i).min(16),
                    );
                }
            }
        }
        let count = values.len() / 8 * 8;
        let stride = 8 * BYTES;
        let slack = (4 * BYTES).next_multiple_of(16) - 4 * BYTES;
        // SAFETY: input blocks hold eight values. Each batch reserves the full
        // output size and the slack needed for the high SIMD lane's final store.
        unsafe {
            let mut i = 0;
            while i < count {
                self.ensure_capacity(stride + slack);
                let n = ((self.buf.len() - self.pos - slack) / stride * 8).min(count - i);
                let mut p = self.buf.as_mut_ptr().add(self.pos).cast::<u8>();
                if PADDED && BYTES != 12 && has_zero {
                    for j in (0..n).step_by(8) {
                        let input = values.as_ptr().add(i + j);
                        let v = _mm256_loadu_si256(input.cast());
                        if _mm256_testz_si256(v, v) != 0 {
                            ptr::copy_nonoverlapping(b"0 0 0 0 0 0 0 0 ".as_ptr(), p, 16);
                            p = p.add(16);
                        } else {
                            store8::<BYTES>(p, fields::<BYTES, PADDED>(input));
                            p = p.add(stride);
                        }
                    }
                    self.pos = p.offset_from(self.buf.as_ptr().cast::<u8>()) as usize;
                    i += n;
                    continue;
                }
                let mut previous = fields::<BYTES, PADDED>(values.as_ptr().add(i));
                for j in (8..n).step_by(8) {
                    let next = fields::<BYTES, PADDED>(values.as_ptr().add(i + j));
                    store8::<BYTES>(p, previous);
                    previous = next;
                    p = p.add(stride);
                }
                store8::<BYTES>(p, previous);
                i += n;
                self.pos += n * BYTES;
            }
        }
        count
    }

    #[inline(always)]
    pub fn u64(&mut self, x: u64) {
        self.ensure_capacity(20);
        unsafe { self.write_u64_unchecked(x) }
    }

    impl_write_signed!(
        #[inline] i8, u8, write_u8_unchecked, 4;
        #[inline] i16, u16, write_u16_unchecked, 5;
        #[inline] i32, u32, write_u32_unchecked, 10;
        #[inline(always)] i64, u64, write_u64_unchecked, 20;
    );

    #[inline(always)]
    pub fn usize(&mut self, x: usize) {
        if usize::BITS == 64 {
            self.u64(x as u64);
        } else {
            self.u32(x as u32);
        }
    }

    #[inline(always)]
    pub fn isize(&mut self, x: isize) {
        if isize::BITS == 64 {
            self.i64(x as i64);
        } else {
            self.i32(x as i32);
        }
    }

    pub fn u128(&mut self, mut x: u128) {
        const BASE: u128 = 10_000_000_000_000_000_000;
        let mut groups = [0u64; 2];
        let mut len = 0;
        while x > u64::MAX as u128 {
            groups[len] = (x % BASE) as u64;
            x /= BASE;
            len += 1;
        }
        self.u64(x as u64);
        for &x in groups[..len].iter().rev() {
            self.ensure_capacity(19);
            unsafe {
                ptr::copy_nonoverlapping(
                    DIGIT4[(x / 10_000_000_000_000_000) as usize]
                        .as_ptr()
                        .add(1),
                    self.buf.as_mut_ptr().add(self.pos).cast(),
                    3,
                );
                self.pos += 3;
                self.write_digit4_unchecked((x / 1_000_000_000_000 % 10000) as usize);
                self.write_digit4_unchecked((x / 100_000_000 % 10000) as usize);
                self.write_digit4_unchecked((x / 10000 % 10000) as usize);
                self.write_digit4_unchecked((x % 10000) as usize);
            }
        }
    }

    pub fn i128(&mut self, x: i128) {
        if x < 0 {
            self.byte(b'-');
        }
        self.u128(x.unsigned_abs());
    }

    #[inline]
    pub fn byte(&mut self, b: u8) {
        self.ensure_capacity(1);
        unsafe { self.write_byte_unchecked(b) }
    }

    /// Writes the UTF-8 encoding of bytes interpreted as Latin-1 characters.
    pub fn latin1(&mut self, values: impl Iterator<Item = u8>) {
        let mut values = values.fuse();
        let mut block = [0; 1024];
        loop {
            let mut len = 0;
            for (dst, value) in block.iter_mut().zip(values.by_ref()) {
                *dst = value;
                len += 1;
            }
            let bytes = &block[..len];
            if !bytes.is_ascii() {
                for byte in bytes.iter().copied().chain(values) {
                    char::from(byte).fast_print(self);
                }
                return;
            }
            self.bytes(bytes);
            if len < block.len() {
                return;
            }
        }
    }

    #[inline(always)]
    pub fn bytes(&mut self, s: &[u8]) {
        if s.len() > self.buf.len() {
            self.flush_buf();
            self.inner.write_all(s).unwrap();
        } else {
            self.ensure_capacity(s.len());
            unsafe {
                ptr::copy_nonoverlapping(
                    s.as_ptr(),
                    self.buf.as_mut_ptr().add(self.pos).cast(),
                    s.len(),
                );
            }
            self.pos += s.len();
        }
    }
}

impl<W: Write> fmt::Write for FastOutput<W> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        self.bytes(s.as_bytes());
        Ok(())
    }
}

#[cfg(kani)]
mod verification {
    use super::*;

    macro_rules! proof_integer_input {
        ($name:ident, $ty:ident, $digits:expr, $negative:expr) => {
            #[kani::proof]
            #[kani::unwind(6)]
            fn $name() {
                let bytes: [u8; 40] = kani::any();
                let len = kani::any::<u8>() as usize;
                let offset = kani::any::<u8>() as usize;
                let negative: bool = $negative;
                let start = offset + negative as usize;
                kani::assume((1..=$digits).contains(&len) && offset < 8);
                kani::assume(!negative || bytes[offset] == b'-');
                kani::assume(bytes[start + len].is_ascii_whitespace());
                let mut expected = 0i64;
                for i in 0..len {
                    let digit = bytes[start + i];
                    kani::assume(digit.is_ascii_digit());
                    expected = expected * 10 + (digit - b'0') as i64;
                }
                if negative {
                    expected = -expected;
                }
                kani::assume(($ty::MIN as i64..=$ty::MAX as i64).contains(&expected));
                // One valid token, one delimiter, and 16 initialized padding bytes.
                let mut input =
                    unsafe { FastInput::from_slice(&bytes[offset..start + len + 17]) };
                let actual = unsafe { input.$ty() };
                kani::assert(
                    actual as i64 == expected,
                    concat!(
                        "For every valid ", stringify!($ty), " decimal token of one through ",
                        stringify!($digits),
                        " digits, with any ASCII whitespace delimiter and initialized padding, the little-endian SWAR parser returns its value, including leading zeros and every byte alignment"
                    ),
                );
                kani::assert(
                    input.ptr == unsafe { bytes.as_ptr().add(start + len + 1) },
                    concat!("Parsing a ", stringify!($ty), " consumes exactly its optional minus sign, digits and one delimiter"),
                );
                kani::cover!(len == $digits && expected == $ty::MAX as i64 && offset == 7);
                kani::cover!(expected == $ty::MIN as i64);
                kani::cover!(len == 1 && expected == 0);
            }
        };
    }

    proof_integer_input!(proof_u8_input, u8, 3, false);
    proof_integer_input!(proof_u16_input, u16, 5, false);
    proof_integer_input!(proof_i8_input, i8, 3, kani::any());
    proof_integer_input!(proof_i16_input, i16, 5, kani::any());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::Xorshift;
    use crate::tools::testutil::integer_boundary_values;

    #[test]
    fn test_integer_io() {
        let mut rng = Xorshift::default();
        macro_rules! check {
            ($($ty:ident),*) => {$(
                for offset in 0..64 {
                    let mut values = integer_boundary_values!($ty);
                    if $ty::BITS <= 16 && offset == 0 {
                        values.extend($ty::MIN..=$ty::MAX);
                    }
                    let n = rng.random(0..=1000);
                    values.extend((0..n).map(|_| {
                        let x: $ty = rng.random(..);
                        x >> rng.random(0..$ty::BITS)
                    }));
                    let mut input = vec![b' '; offset];
                    for x in &values {
                        write!(input, "{}{}", x, char::from([b' ', b'\n', b'\t'][rng.random(0usize..3)])).unwrap();
                    }
                    input.extend_from_slice(&[b' '; 16]);
                    let input = input.into_boxed_slice();
                    let mut reader = unsafe { FastInput::from_slice(&input[offset..]) };
                    for &x in &values { assert_eq!(unsafe { reader.$ty() }, x); }
                    let mut output = Vec::new();
                    {
                        let mut writer = FastOutput::with_capacity(offset, &mut output);
                        for &x in &values { writer.$ty(x); writer.byte(b'\n'); }
                    }
                    let expected: String = values.iter().map(|x| format!("{x}\n")).collect();
                    assert_eq!(output, expected.as_bytes());
                }
            )*};
        }
        check!(
            u8, u16, u32, u64, u128, usize, i8, i16, i32, i64, i128, isize
        );
        for value in integer_boundary_values!(u32)
            .into_iter()
            .filter(|&v| v < 100_000_000)
            .chain(rng.random_iter(0..100_000_000u32).take(1000))
        {
            let input = format!("{value}                 ");
            let mut reader = unsafe { FastInput::from_slice(input.as_bytes()) };
            assert_eq!(unsafe { reader.u32_small() }, value);
        }
    }

    #[test]
    fn test_extend_u32() {
        let mut rng = Xorshift::default();
        let boundaries = integer_boundary_values!(u32);
        for n in [
            0, 1, 7, 8, 9, 255, 256, 257, 543, 544, 545, 65567, 65568, 65569,
        ] {
            for mode in 0..4 {
                let values: Vec<u32> = (0..n)
                    .map(|i| {
                        if i < boundaries.len() {
                            boundaries[i]
                        } else {
                            match mode {
                                1 => rng.random(0..10),
                                3 if i < n / 2 => rng.random(0..10),
                                _ => rng.random(..),
                            }
                        }
                    })
                    .collect();
                let mut bytes = Vec::new();
                for &value in &values {
                    if mode == 2 {
                        write!(bytes, "{value:010}").unwrap();
                    } else {
                        write!(bytes, "{value}").unwrap();
                    }
                    bytes.push([b' ', b'\n', b'\t', b'\r', 12][rng.random(0usize..5)]);
                }
                bytes.extend_from_slice(b"-12345 END                 ");
                let mut input = unsafe { FastInput::from_slice(&bytes) };
                let mut actual = vec![u32::MAX; 17];
                unsafe { input.extend_u32(&mut actual, n) };
                assert_eq!(&actual[..17], &[u32::MAX; 17]);
                assert_eq!(&actual[17..], values);
                assert_eq!(unsafe { input.i32() }, -12345);
                assert_eq!(unsafe { input.bytes() }, b"END");
            }
        }
    }

    #[test]
    fn test_extend_i32() {
        let mut rng = Xorshift::default();
        let boundaries = integer_boundary_values!(i32);
        let mut text = String::new();
        for i in 0..65569 {
            use std::fmt::Write;
            let value = match i % 8 {
                0 => i32::MIN,
                1 => i32::MAX,
                2 => boundaries[(i / 8) % boundaries.len()],
                3 => rng.random(-9..=9),
                4 => 0,
                _ => rng.random(..),
            };
            match i % 4 {
                0 if value == 0 => text.push_str("-0000000000 "),
                0 | 1 => {
                    let width = 10 + usize::from(value < 0);
                    write!(text, "{value:0width$} ").unwrap();
                }
                _ => writeln!(text, "{value}").unwrap(),
            }
        }
        let expected: Vec<i32> = text
            .split_ascii_whitespace()
            .map(|s| s.parse().unwrap())
            .collect();
        text.push_str("-12345                 ");
        for n in [
            0, 1, 2, 7, 8, 9, 255, 256, 257, 543, 544, 545, 65567, 65568, 65569,
        ] {
            let mut input = unsafe { FastInput::from_slice(text.as_bytes()) };
            let mut actual = vec![42; 3];
            unsafe { input.extend_i32(&mut actual, n) };
            assert_eq!(&actual[..3], &[42; 3]);
            assert_eq!(&actual[3..], &expected[..n]);
            assert_eq!(
                unsafe { input.i32() },
                expected.get(n).copied().unwrap_or(-12345)
            );
        }
        for width in 1..=10 {
            use std::fmt::Write;
            let mut text = String::new();
            for i in 0..2048 {
                let value = if i / 8 == 86 || i % 337 == 336 {
                    -1
                } else {
                    i % 10
                };
                write!(text, "{value:0width$} ").unwrap();
            }
            let expected: Vec<i32> = text
                .split_ascii_whitespace()
                .map(|s| s.parse().unwrap())
                .collect();
            text.push_str("42                ");
            let mut input = unsafe { FastInput::from_slice(text.as_bytes()) };
            let mut actual = Vec::new();
            unsafe { input.extend_i32(&mut actual, expected.len()) };
            assert_eq!(actual, expected);
            assert_eq!(unsafe { input.i32() }, 42);
        }
    }

    #[test]
    fn test_words_u32() {
        let mut rng = Xorshift::default();
        let mut values = Vec::new();
        for log in 0..=9 {
            let power = 10u32.pow(log);
            let lo = if log == 0 { 0 } else { power };
            let hi = power.checked_mul(10).map_or(u32::MAX, |v| v - 1);
            values.extend((0..1024).map(|i| match i % 16 {
                0 => lo,
                1 => hi,
                _ => rng.random(lo..=hi),
            }));
            values.extend((0..1024).map(|i| if i % 2 == 0 { 0 } else { hi }));
        }
        values.extend([0; 2048]);
        values.extend((0..2048).map(|i| if i % 129 == 0 { u32::MAX } else { 0 }));
        values.extend(integer_boundary_values!(u32));
        for capacity in [0, 32, 91, 92, 93, 191, 192, 193, 4096, 1 << 18] {
            for len in [
                0,
                1,
                7,
                8,
                9,
                15,
                16,
                17,
                31,
                32,
                33,
                47,
                1023,
                1024,
                1025,
                values.len(),
            ] {
                let mut actual = Vec::new();
                {
                    let mut out = FastOutput::with_capacity(capacity, &mut actual);
                    out.byte(b'!');
                    out.words_u32(&values[..len]);
                    out.byte(b'?');
                }
                assert_eq!(actual.first(), Some(&b'!'));
                assert_eq!(actual.last(), Some(&b'?'));
                if len > 0 {
                    assert_eq!(actual[actual.len() - 2], b' ');
                }
                let text = std::str::from_utf8(&actual[1..actual.len() - 1]).unwrap();
                assert!(
                    text.split_ascii_whitespace()
                        .map(|s| s.parse::<u32>().unwrap())
                        .eq(values[..len].iter().copied())
                );
            }
        }
    }

    #[test]
    fn test_input_bytes() {
        let mut rng = Xorshift::new_with_seed(612971);
        for _ in 0..512 {
            let offset = rng.random(0..64);
            let mut input: Vec<u8> = (0..offset).map(|_| rng.random(..)).collect();
            let mut expected = Vec::new();
            for _ in 0..rng.random(1..32) {
                let len = if rng.rand(4) == 0 {
                    rng.random(0..10000)
                } else {
                    rng.random(0..128)
                };
                let ascii = rng.rand(2) == 0;
                let token: Vec<u8> = (0..len)
                    .map(|_| {
                        loop {
                            let byte: u8 = if ascii {
                                rng.random(33..127)
                            } else {
                                rng.random(..)
                            };
                            if !byte.is_ascii_whitespace() {
                                break byte;
                            }
                        }
                    })
                    .collect();
                input.extend_from_slice(&token);
                input.push([b' ', b'\t', b'\n', b'\r', 12][rng.random(0usize..5)]);
                expected.push(token);
            }
            input.extend([b' '; 16]);
            // SAFETY: input remains alive and every field has a delimiter followed by padding.
            let mut reader = unsafe { FastInput::from_slice(&input[offset..]) };
            for token in expected {
                // SAFETY: byte fields need not be UTF-8; each read consumes one delimited field.
                assert_eq!(unsafe { reader.bytes() }, token);
            }
        }
    }

    #[test]
    fn test_fill_decimals_output_bounds() {
        for n in [255, 256, 257, 544, 545, 32831, 32832, 32833] {
            let text = format!("0 {} {}42                 ", u32::MAX, "0 ".repeat(n - 2));
            let mut reader = unsafe { FastInput::from_slice(text.as_bytes()) };
            let mut output = vec![1; n + 64];
            unsafe { reader.fill_decimals::<false>(output.as_mut_ptr(), n) };
            assert_eq!(output[0], 0);
            assert_eq!(output[1], u32::MAX);
            assert!(output[2..n].iter().all(|&v| v == 0));
            assert_eq!(&output[n..], &[1; 64]);
            assert_eq!(unsafe { reader.u32() }, 42);
        }
    }

    #[test]
    fn test_signed_words() {
        let limits = integer_boundary_values!(i32);
        let values: Vec<_> = (0..4097)
            .map(|i| match (i + i / 16) % 4 {
                0 => i32::MIN,
                1 => i32::MAX,
                2 => limits[(i / 4) % limits.len()],
                _ => 0,
            })
            .collect();
        for capacity in [32, 95, 96, 97, 191, 192, 193, 4096] {
            for len in [7, 8, 9, 15, 16, 17, 47, 1023, 1024, 1025, values.len()] {
                let mut actual = Vec::new();
                {
                    let mut output = FastOutput::with_capacity(capacity, &mut actual);
                    output.byte(b'!');
                    output.sized_words(&values[..len]);
                    output.byte(b'?');
                }
                assert_eq!(actual[0], b'!');
                assert!(actual.ends_with(b" ?"));
                let text = std::str::from_utf8(&actual[1..actual.len() - 1]).unwrap();
                let mut words = text.split_ascii_whitespace();
                assert_eq!(words.next().unwrap().parse::<usize>().unwrap(), len);
                assert!(
                    words
                        .map(|s| s.parse::<i32>().unwrap())
                        .eq(values[..len].iter().copied())
                );
            }
        }
    }

    #[test]
    fn test_full_width_leading_zeroes() {
        macro_rules! check {
            ($ty:ident, $width:expr) => {{
                let values = integer_boundary_values!($ty);
                let mut text = String::new();
                for &value in &values {
                    use std::fmt::Write;
                    write!(
                        text,
                        "{value:0width$}\t",
                        width = $width + usize::from(value.to_string().starts_with('-'))
                    )
                    .unwrap();
                }
                text.push_str("END                 ");
                // SAFETY: initialized input has exact typed tokens, delimiters, and padding.
                let mut input = unsafe { FastInput::from_slice(text.as_bytes()) };
                for expected in values {
                    // SAFETY: each token was formatted from a value of the same type.
                    assert_eq!(unsafe { input.$ty() }, expected);
                }
                // SAFETY: the final field is delimited and is read within the input's lifetime.
                assert_eq!(unsafe { input.bytes() }, b"END");
            }};
        }
        check!(u64, 20);
        check!(i64, 19);
        check!(u128, 39);
        check!(i128, 39);
    }
}
