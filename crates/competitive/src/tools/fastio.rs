use super::{FastPrint, ScanSource};
use std::{
    borrow::Borrow,
    fmt,
    fs::File,
    io::{Read, Write, stdout},
    marker::PhantomData,
    mem::MaybeUninit,
    os::fd::AsFd,
    ptr,
    str::FromStr,
};

#[repr(align(64))]
struct Aligned<T>(T);

#[cfg(target_arch = "x86_64")]
static KEEP: Aligned<[u8; 80]> = Aligned(
    const {
        let mut a = [0u8; 80];
        let mut i = 40;
        while i < 80 {
            a[i] = 0x0f;
            i += 1;
        }
        a
    },
);

#[cfg(target_arch = "x86_64")]
static SHUF48: Aligned<[u8; 48]> = Aligned(
    const {
        let mut t = [128; 48];
        let mut i = 0;
        while i < 16 {
            t[16 + i] = i as u8;
            i += 1;
        }
        t
    },
);

static DIGIT4: Aligned<[u32; 10000]> = Aligned(
    const {
        let mut arr = [0u32; 10000];
        let mut i = 0;
        while i < 10000 {
            arr[i] = u32::from_le_bytes([
                b'0' + (i / 1000) as u8,
                b'0' + (i / 100 % 10) as u8,
                b'0' + (i / 10 % 10) as u8,
                b'0' + (i % 10) as u8,
            ]);
            i += 1;
        }
        arr
    },
);

#[cfg(target_arch = "x86_64")]
const DECIMAL_BATCH: usize = 256;
const OUTPUT_SLACK: usize = 128;

#[inline(always)]
fn low_byte_mask(word: u64) -> u64 {
    word.wrapping_sub(0x2121_2121_2121_2121) & !word & 0x8080_8080_8080_8080
}

#[inline(always)]
fn decimal4(digits: u32) -> u32 {
    let pairs = digits.wrapping_mul(10).wrapping_add(digits >> 8) & 0x00ff_00ff;
    pairs.wrapping_mul(100).wrapping_add(pairs >> 16) & 0xffff
}

#[inline(always)]
fn decimal8(digits: u64) -> u32 {
    let pairs = digits.wrapping_mul(10).wrapping_add(digits >> 8) & 0x00ff_00ff_00ff_00ff;
    let fours = pairs.wrapping_mul(100).wrapping_add(pairs >> 16) & 0x0000_ffff_0000_ffff;
    fours.wrapping_mul(10000).wrapping_add(fours >> 32) as u32
}

#[inline(always)]
fn divmod_1e19(x: u128) -> (u128, u64) {
    // M = ceil(2^192 / 10^19) - 2^128; exact for all u128 values.
    const M: u128 = 0xd83c_94fb_6d2a_c34a_5663_d3c7_a0d8_65cb;
    const D: u128 = 10_000_000_000_000_000_000;
    let a0 = x as u64 as u128;
    let a1 = (x >> 64) as u64 as u128;
    let b0 = M as u64 as u128;
    let b1 = (M >> 64) as u64 as u128;
    let lo = a0 * b0;
    let m1 = a1 * b0 + (lo >> 64);
    let m2 = a0 * b1 + (m1 as u64 as u128);
    let hi = a1 * b1 + (m1 >> 64) + (m2 >> 64);
    let (sum, carry) = x.overflowing_add(hi);
    let q = (sum >> 64) | (u128::from(carry) << 64);
    (q, x.wrapping_sub(q.wrapping_mul(D)) as u64)
}

#[cfg(target_arch = "x86_64")]
#[inline(always)]
unsafe fn sep64_sse2<const TEXT: bool>(w: *const u8) -> u64 {
    use std::arch::x86_64::*;
    // SAFETY: caller guarantees `w` is 64-byte aligned and covers 64 initialized bytes.
    unsafe {
        let mask16 = |p: *const u8| {
            let bytes = _mm_load_si128(p.cast());
            let markers = if TEXT {
                let off = _mm_sub_epi8(bytes, _mm_set1_epi8(9));
                let ctrl = _mm_cmpeq_epi8(_mm_min_epu8(off, _mm_set1_epi8(4)), off);
                let vt = _mm_cmpeq_epi8(bytes, _mm_set1_epi8(11));
                let sp = _mm_cmpeq_epi8(bytes, _mm_set1_epi8(32));
                _mm_or_si128(sp, _mm_andnot_si128(vt, ctrl))
            } else {
                _mm_cmpgt_epi8(_mm_set1_epi8(33), bytes)
            };
            _mm_movemask_epi8(markers) as u32 as u64
        };
        let low = mask16(w) | (mask16(w.add(16)) << 16);
        let high = mask16(w.add(32)) | (mask16(w.add(48)) << 16);
        low | (high << 32)
    }
}

#[cfg(target_arch = "x86_64")]
#[inline(always)]
fn reduce_digits<const WIDE: bool>(d: std::arch::x86_64::__m128i) -> u64 {
    use std::arch::x86_64::*;
    unsafe {
        let q = if WIDE && cfg!(target_feature = "ssse3") {
            _mm_madd_epi16(
                _mm_maddubs_epi16(d, _mm_set1_epi16(0x010a)),
                _mm_set1_epi32(0x0001_0064),
            )
        } else if WIDE {
            let even = _mm_and_si128(d, _mm_set1_epi16(0x00ff));
            let odd = _mm_srli_epi16::<8>(d);
            _mm_add_epi32(
                _mm_madd_epi16(even, _mm_set1_epi32(0x000a_03e8)),
                _mm_madd_epi16(odd, _mm_set1_epi32(0x0001_0064)),
            )
        } else {
            let words = _mm_unpacklo_epi8(d, _mm_setzero_si128());
            let pairs = _mm_madd_epi16(words, _mm_set1_epi32(0x0001_000a));
            _mm_madd_epi16(_mm_packs_epi32(pairs, pairs), _mm_set1_epi32(0x0001_0064))
        };
        let oct = _mm_madd_epi16(_mm_packs_epi32(q, q), _mm_set1_epi32(0x0001_2710));
        if WIDE {
            _mm_cvtsi128_si64(_mm_add_epi64(
                _mm_mul_epu32(oct, _mm_set1_epi32(100_000_000)),
                _mm_srli_epi64::<32>(oct),
            )) as u64
        } else {
            u64::from(_mm_cvtsi128_si32(oct) as u32)
        }
    }
}

#[cfg(target_arch = "x86_64")]
#[inline(always)]
unsafe fn parse_digits<const DIGITS: u8>(end: *const u8, len: usize) -> u64 {
    use std::arch::x86_64::*;
    unsafe {
        let kp = KEEP.0.as_ptr().add(len + if DIGITS > 8 { 24 } else { 32 });
        if DIGITS > 8 {
            let d = _mm_and_si128(
                _mm_loadu_si128(end.sub(16).cast()),
                _mm_loadu_si128(kp.cast()),
            );
            reduce_digits::<true>(d)
        } else {
            let d = _mm_and_si128(
                _mm_loadl_epi64(end.sub(8).cast()),
                _mm_loadl_epi64(kp.cast()),
            );
            reduce_digits::<false>(d)
        }
    }
}

#[cfg(target_arch = "x86_64")]
#[inline(always)]
unsafe fn parse20(end: *const u8, len: usize) -> u64 {
    unsafe {
        #[cfg(target_feature = "avx2")]
        {
            parse20_avx2(end, len)
        }
        #[cfg(not(target_feature = "avx2"))]
        {
            let kp = KEEP.0.as_ptr().add(len + 20);
            let top =
                end.sub(20).cast::<u32>().read_unaligned() & kp.cast::<u32>().read_unaligned();
            u64::from(decimal4(top))
                .wrapping_mul(10_000_000_000_000_000)
                .wrapping_add(parse_digits::<16>(end, len))
        }
    }
}

#[cfg(target_arch = "x86_64")]
#[inline]
#[target_feature(enable = "avx2")]
unsafe fn parse20_avx2(end: *const u8, len: usize) -> u64 {
    use std::arch::x86_64::*;
    // SAFETY: the padded input contains the 32 bytes ending at end, with at most 20 digits.
    let d = unsafe {
        let raw = _mm256_loadu_si256(end.sub(32).cast());
        let mask = _mm256_loadu_si256(KEEP.0.as_ptr().add(len + 8).cast());
        _mm256_and_si256(raw, mask)
    };
    let pairs = _mm256_maddubs_epi16(d, _mm256_set1_epi16(0x010a));
    let quads = _mm256_madd_epi16(pairs, _mm256_set1_epi32(0x0001_0064));
    let oct = _mm256_madd_epi16(
        _mm256_packus_epi32(quads, quads),
        _mm256_set1_epi32(0x0001_2710),
    );
    let top = (_mm256_extract_epi64::<0>(oct) as u64) >> 32;
    let tail = _mm256_extract_epi64::<2>(oct) as u64;
    (top * 100_000_000 + u64::from(tail as u32))
        .wrapping_mul(100_000_000)
        .wrapping_add(tail >> 32)
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn scan_ws_blocks_avx2(
    mut w: *const u8,
    limit: *const u8,
    mut mask: u64,
) -> (*const u8, u64) {
    use std::arch::x86_64::*;
    let lut = _mm256_setr_epi8(
        0x20, 0, 0, 0, 0, 0, 0, 0, 0, 0x09, 0x0a, 0, 0x0c, 0x0d, 0, 0, 0x20, 0, 0, 0, 0, 0, 0, 0,
        0, 0x09, 0x0a, 0, 0x0c, 0x0d, 0, 0,
    );
    // SAFETY: caller guarantees every 64-byte aligned block in `w..=limit` is initialized.
    unsafe {
        loop {
            let b0 = _mm256_load_si256(w.cast());
            let b1 = _mm256_load_si256(w.add(32).cast());
            let m0 =
                _mm256_movemask_epi8(_mm256_cmpeq_epi8(b0, _mm256_shuffle_epi8(lut, b0))) as u32;
            let m1 =
                _mm256_movemask_epi8(_mm256_cmpeq_epi8(b1, _mm256_shuffle_epi8(lut, b1))) as u32;
            let m = (u64::from(m0) | (u64::from(m1) << 32)) & mask;
            if m != 0 {
                return (w, m);
            }
            w = w.add(64);
            if w > limit {
                return (w, 0);
            }
            mask = !0u64;
        }
    }
}

#[cfg(target_arch = "x86_64")]
#[cold]
#[inline(never)]
unsafe fn refill_mask(
    ptr: *const u8,
    mut w: *const u8,
    safe_start: *const u8,
    safe_last: *const u8,
    safe_end: *const u8,
) -> (*const u8, u64) {
    // SAFETY: `safe_start..safe_end` guarantees 40 leading bytes and aligned 64-byte blocks.
    unsafe {
        let mut m = if w < safe_last {
            w = w.add(64);
            sep64_sse2::<false>(w)
        } else if w == safe_end && ptr >= safe_start && ptr < safe_end {
            w = ptr.map_addr(|a| a & !63);
            sep64_sse2::<false>(w) & (!0u64 << (ptr.addr() & 63))
        } else {
            return (w, 0);
        };
        while m == 0 {
            if w >= safe_last {
                return (safe_last, 0);
            }
            w = w.add(64);
            m = sep64_sse2::<false>(w);
        }
        (w, m)
    }
}

#[cold]
#[inline(never)]
fn flush_raw<W: Write>(inner: &mut W, base: *mut u8, ptr: *mut u8) -> *mut u8 {
    let len = unsafe { ptr.offset_from(base) as usize };
    if len != 0 {
        let bytes = unsafe { std::slice::from_raw_parts(base, len) };
        inner.write_all(bytes).unwrap();
    }
    base
}

/// # Safety
/// The three pointers must delimit one writable buffer with `base < end <= ptr`
/// and initialized bytes in `base..ptr`.
#[cold]
#[inline(never)]
unsafe fn flush_full<W: Write>(
    inner: &mut W,
    base: *mut u8,
    end: *mut u8,
    ptr: *mut u8,
) -> *mut u8 {
    unsafe {
        let capacity = end.offset_from(base) as usize;
        let tail = ptr.offset_from(base) as usize % capacity;
        let split = ptr.sub(tail);
        flush_raw(inner, base, split);
        ptr::copy(split, base, tail);
        base.add(tail)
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
/// representation within the requested range, without leading zeroes and with
/// an optional `-` for signed types.
///
/// Every read, including iterator reads, must start at an available token.
/// Counted reads require the full declared number of valid records.
/// Reads consume exactly one trailing ASCII whitespace byte. `parse` and
/// `ScanSource` require UTF-8. Slices returned by `bytes` must not outlive the input
/// allocation. `bytes` and `parse` may also read an empty field at a delimiter.
pub struct FastInput<'input> {
    ptr: *const u8,
    end: *const u8,
    #[cfg(target_arch = "x86_64")]
    block: *const u8,
    #[cfg(target_arch = "x86_64")]
    sep_mask: u64,
    #[cfg(target_arch = "x86_64")]
    safe_start: *const u8,
    #[cfg(target_arch = "x86_64")]
    safe_last: *const u8,
    #[cfg(target_arch = "x86_64")]
    safe_end: *const u8,
    _marker: PhantomData<&'input [u8]>,
}

macro_rules! impl_read_signed {
    ($($signed:ident => $unsigned:ident),* $(,)?) => {$(
        /// # Safety
        #[doc = concat!("The next token must meet this reader's `", stringify!($signed), "` input requirements.")]
        #[inline(always)]
        pub unsafe fn $signed(&mut self) -> $signed {
            // SAFETY: the optional minus and the unsigned magnitude belong to the valid token.
            // `'-'` is above ASCII whitespace, so advancing past it preserves `sep_mask`.
            unsafe {
                let s = self.ptr;
                let neg = usize::from(*s == b'-');
                self.ptr = s.add(neg);
                let v = self.$unsigned();
                let mask = (neg as $unsigned).wrapping_neg();
                (v ^ mask).wrapping_sub(mask) as $signed
            }
        }
    )*};
}

impl<'input> FastInput<'input> {
    /// # Safety
    /// `[alloc_start, alloc_end)` must be a valid initialized region containing `[ptr, end]`.
    #[inline]
    unsafe fn from_raw(
        alloc_start: *const u8,
        ptr: *const u8,
        end: *const u8,
        alloc_end: *const u8,
    ) -> Self {
        #[cfg(target_arch = "x86_64")]
        unsafe {
            let (sa, ea) = (alloc_start.addr(), alloc_end.addr());
            let sea = ea & !63;
            let ssa = (sa.saturating_add(63) & !63).max(sa.saturating_add(40));
            let (safe_start, safe_last, safe_end, block, sep_mask) = if ssa < sea && sea >= sa + 64
            {
                let ss = alloc_start.add(ssa - sa);
                let se = alloc_start.add(sea - sa);
                let (b, m) = if ptr >= ss && ptr < se {
                    let w = ptr.map_addr(|a| a & !63);
                    (w, sep64_sse2::<false>(w) & (!0u64 << (ptr.addr() & 63)))
                } else {
                    (se, 0)
                };
                (ss, se.sub(64), se, b, m)
            } else {
                (alloc_end, alloc_end, alloc_end, alloc_end, 0)
            };
            FastInput {
                ptr,
                end,
                block,
                sep_mask,
                safe_start,
                safe_last,
                safe_end,
                _marker: PhantomData,
            }
        }
        #[cfg(not(target_arch = "x86_64"))]
        {
            let _ = (alloc_start, alloc_end);
            FastInput {
                ptr,
                end,
                _marker: PhantomData,
            }
        }
    }

    #[inline(always)]
    fn invalidate_mask(&mut self) {
        #[cfg(target_arch = "x86_64")]
        {
            self.block = self.safe_end;
            self.sep_mask = 0;
        }
    }

    #[cfg(target_arch = "x86_64")]
    #[inline(always)]
    unsafe fn tok_fast(&mut self) -> Option<(*const u8, usize)> {
        unsafe {
            let (mut m, mut w) = (self.sep_mask, self.block);
            if m == 0 {
                (w, m) = refill_mask(self.ptr, w, self.safe_start, self.safe_last, self.safe_end);
                if m == 0 {
                    (self.block, self.sep_mask) = (w, 0);
                    return None;
                }
            }
            let e = w.add(m.trailing_zeros() as usize);
            let l = e.offset_from(self.ptr) as usize;
            m &= m - 1;
            if m == 0 && w < self.safe_last {
                w = w.add(64);
                m = sep64_sse2::<false>(w);
            }
            (self.block, self.sep_mask, self.ptr) = (w, m, e.add(1));
            Some((e, l))
        }
    }

    /// Reads all of stdin and retains its storage until process exit.
    ///
    /// # Safety
    /// Stdin must be open and unread. A mapped input file must not be modified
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
                let reserved = page + mapped + page;
                // MAP_PRIVATE | MAP_ANONYMOUS reserves zero pages before and after the file.
                let region = mmap(ptr::null_mut(), reserved, 1, 2 | 0x20, -1, 0);
                if region as isize != -1 {
                    let base = region.cast::<u8>();
                    let data = base.add(page);
                    // MAP_FIXED replaces only the file portion of our own reservation.
                    if mmap(data.cast(), len, 1, 2 | 0x10, 0, 0) as isize != -1 {
                        return Self::from_raw(base, data, data.add(len), base.add(reserved));
                    }
                    assert_eq!(munmap(region, reserved), 0);
                }
            }
        }
        const PAD: usize = 64;
        let mut buf = vec![0u8; PAD];
        stdin.read_to_end(&mut buf).unwrap();
        let len = buf.len() - PAD;
        buf.resize(buf.len() + PAD, b' ');
        let total = buf.len();
        let base = Box::into_raw(buf.into_boxed_slice()).cast::<u8>();
        unsafe {
            let data = base.add(PAD);
            Self::from_raw(base, data, data.add(len), base.add(total))
        }
    }

    /// # Safety
    /// `s` must contain at least 16 initialized padding bytes after its final
    /// token delimiter. Its allocation must remain valid and unchanged while
    /// this reader or any slices returned by it are in use.
    /// Subsequent `ScanSource` reads must satisfy this type's token requirements.
    pub unsafe fn from_slice(s: &'input [u8]) -> Self {
        let base = s.as_ptr();
        unsafe { Self::from_raw(base, base, base.add(s.len() - 16), base.add(s.len())) }
    }

    /// Skips ASCII whitespace without advancing beyond the input.
    #[inline]
    pub fn skip_whitespace(&mut self) {
        unsafe {
            while self.ptr < self.end && (*self.ptr).is_ascii_whitespace() {
                self.ptr = self.ptr.add(1);
            }
        }
        self.invalidate_mask();
    }

    #[inline(always)]
    pub unsafe fn u8(&mut self) -> u8 {
        unsafe {
            #[cfg(target_arch = "x86_64")]
            if let Some((e, l)) = self.tok_fast() {
                let mask = KEEP.0.as_ptr().add(l + 36).cast::<u32>().read_unaligned();
                return decimal4(e.sub(4).cast::<u32>().read_unaligned() & mask) as u8;
            }
            let digits = self.ptr.cast::<u32>().read_unaligned() ^ 0x3030_3030;
            let len = (digits & 0xf0f0_f0f0).trailing_zeros() / 8;
            self.ptr = self.ptr.add(len as usize + 1);
            decimal4(digits.wrapping_shl(32 - 8 * len)) as u8
        }
    }

    #[inline(always)]
    pub unsafe fn u16(&mut self) -> u16 {
        unsafe {
            #[cfg(target_arch = "x86_64")]
            if let Some((e, l)) = self.tok_fast() {
                return parse_digits::<8>(e, l) as u16;
            }
            let digits = self.ptr.cast::<u64>().read_unaligned() ^ 0x3030_3030_3030_3030;
            let len = (digits & 0xf0f0_f0f0_f0f0_f0f0).trailing_zeros() / 8;
            self.ptr = self.ptr.add(len as usize + 1);
            decimal8(digits.wrapping_shl(64 - 8 * len)) as u16
        }
    }

    #[cfg_attr(target_arch = "x86_64", cold, inline(never))]
    #[cfg_attr(not(target_arch = "x86_64"), inline)]
    unsafe fn read_uint_scalar<T>(&mut self, zero: T, mut step: impl FnMut(T, u8) -> T) -> T {
        let mut value = zero;
        unsafe {
            loop {
                let d = (*self.ptr).wrapping_sub(b'0');
                self.ptr = self.ptr.add(1);
                if d >= 10 {
                    return value;
                }
                value = step(value, d);
            }
        }
    }

    /// # Safety
    /// The next token must meet this reader's `u32` input requirements.
    #[inline(always)]
    pub unsafe fn u32(&mut self) -> u32 {
        unsafe { self.read_bounded_int::<false, 10>() as u32 }
    }

    /// # Safety
    /// The next token must meet this reader's 64-bit integer input requirements.
    /// Its magnitude must fit in 8 decimal digits if `DIGITS <= 8`, or 16 otherwise.
    #[inline(always)]
    pub unsafe fn read_bounded_int<const SIGNED: bool, const DIGITS: u8>(&mut self) -> u64 {
        unsafe {
            let neg = usize::from(SIGNED && *self.ptr == b'-');
            self.ptr = self.ptr.add(neg);
            let mask = (neg as u64).wrapping_neg();
            #[cfg(target_arch = "x86_64")]
            let start = self.ptr;
            #[cfg(target_arch = "x86_64")]
            if let Some((e, l)) = self.tok_fast() {
                if DIGITS == 1 && l == 1 {
                    return (u64::from(*start & 15) ^ mask).wrapping_sub(mask);
                }
                #[cfg(target_feature = "ssse3")]
                if DIGITS == 10 {
                    use std::arch::x86_64::*;
                    let digits = _mm_and_si128(_mm_loadu_si128(start.cast()), _mm_set1_epi8(15));
                    let align = _mm_loadu_si128(SHUF48.0.as_ptr().add(l).cast());
                    let v = reduce_digits::<true>(_mm_shuffle_epi8(digits, align));
                    return (v ^ mask).wrapping_sub(mask);
                }
                let v = parse_digits::<DIGITS>(e, l);
                return (v ^ mask).wrapping_sub(mask);
            }
            let v =
                self.read_uint_scalar(0u64, |a, d| a.wrapping_mul(10).wrapping_add(u64::from(d)));
            (v ^ mask).wrapping_sub(mask)
        }
    }

    /// # Safety
    /// The next token must meet this reader's `u64` input requirements.
    #[inline]
    pub unsafe fn u64(&mut self) -> u64 {
        unsafe {
            #[cfg(target_arch = "x86_64")]
            if let Some((e, l)) = self.tok_fast() {
                return parse20(e, l);
            }
            self.read_uint_scalar(0u64, |v, d| v.wrapping_mul(10).wrapping_add(u64::from(d)))
        }
    }

    /// # Safety
    /// The next token must meet this reader's `u128` input requirements.
    #[inline(always)]
    pub unsafe fn u128(&mut self) -> u128 {
        unsafe {
            #[cfg(target_arch = "x86_64")]
            if let Some((e, l)) = self.tok_fast() {
                let lo = parse_digits::<16>(e, l);
                if l <= 16 {
                    return u128::from(lo);
                }
                let mid = parse_digits::<16>(e.sub(16), l - 16);
                let top = decimal8(
                    e.sub(40).cast::<u64>().read_unaligned()
                        & KEEP.0.as_ptr().add(l).cast::<u64>().read_unaligned(),
                );
                const B: u128 = 10_000_000_000_000_000;
                return (u128::from(top) * B + u128::from(mid)) * B + u128::from(lo);
            }
            self.read_uint_scalar(0u128, |v, d| v.wrapping_mul(10).wrapping_add(u128::from(d)))
        }
    }

    #[inline(always)]
    pub unsafe fn usize(&mut self) -> usize {
        unsafe {
            if usize::BITS == 64 {
                self.u64() as usize
            } else {
                self.u32() as usize
            }
        }
    }

    impl_read_signed!(i8 => u8, i16 => u16, i32 => u32, i64 => u64, i128 => u128);

    #[inline(always)]
    pub unsafe fn isize(&mut self) -> isize {
        unsafe {
            if isize::BITS == 64 {
                self.i64() as isize
            } else {
                self.i32() as isize
            }
        }
    }

    /// # Safety
    /// The next `count` tokens must meet the reader's `i32` or `u32` contract
    /// and the destination must be aligned, writable for `count` elements, and
    /// disjoint from the input.
    pub unsafe fn fill_decimals<const SIGNED: bool>(&mut self, dst: *mut u32, count: usize) {
        #[cfg_attr(not(target_arch = "x86_64"), allow(unused_mut))]
        let mut written = 0;
        #[cfg(target_arch = "x86_64")]
        if count >= DECIMAL_BATCH
            && is_x86_feature_detected!("avx2")
            && is_x86_feature_detected!("bmi1")
        {
            unsafe {
                while count - written >= DECIMAL_BATCH {
                    let (next, n) = Self::bulk_chunk_avx2::<SIGNED>(
                        self.ptr,
                        count - written,
                        dst.add(written),
                    );
                    if n == 0 {
                        break;
                    }
                    (self.ptr, written) = (next, written + n);
                }
            }
            self.invalidate_mask();
        }
        for i in written..count {
            unsafe {
                let v = if SIGNED {
                    self.i32() as u32
                } else {
                    self.u32()
                };
                dst.add(i).write(v);
            }
        }
    }

    /// # Safety
    /// The next `count` tokens must meet the reader's `i64` or `u64` contract,
    /// according to `SIGNED`. The destination must be aligned, writable for
    /// `count` elements, and disjoint from the input.
    pub unsafe fn fill_wide_decimals<const SIGNED: bool>(&mut self, dst: *mut u64, count: usize) {
        #[cfg_attr(not(target_arch = "x86_64"), allow(unused_mut))]
        let mut written = 0;
        #[cfg(target_arch = "x86_64")]
        if count >= DECIMAL_BATCH
            && is_x86_feature_detected!("avx2")
            && is_x86_feature_detected!("bmi1")
        {
            written = unsafe { self.fill_wide_decimals_avx2::<SIGNED>(dst, count) };
        }
        for i in written..count {
            unsafe {
                let v = if SIGNED {
                    self.i64() as u64
                } else {
                    self.u64()
                };
                dst.add(i).write(v);
            }
        }
    }

    #[cfg(target_arch = "x86_64")]
    #[inline(never)]
    #[target_feature(enable = "avx2,bmi1")]
    unsafe fn bulk_chunk_avx2<const SIGNED: bool>(
        mut p: *const u8,
        mut left_n: usize,
        mut dst: *mut u32,
    ) -> (*const u8, usize) {
        use std::arch::x86_64::*;
        let (sp, zero) = (_mm256_set1_epi8(33), _mm256_set1_epi8(b'0' as i8));
        let (w1, w2) = (_mm256_set1_epi16(0x010a), _mm256_set1_epi32(0x0001_0064));
        let w3 = _mm256_set1_epi32(0x0001_2710);
        let c1e8 = _mm256_set1_epi32(100_000_000);
        let perm = _mm256_setr_epi32(0, 4, 1, 5, 2, 6, 3, 7);
        let sh = SHUF48.0.as_ptr();
        unsafe {
            let sep32 = |q: *const u8| {
                _mm256_movemask_epi8(_mm256_cmpgt_epi8(sp, _mm256_loadu_si256(q.cast()))) as u32
            };
            let ld = |q: *const u8| _mm_loadu_si128(q.cast());
            let parse_pair = |win: __m256i, rows: __m256i, bias: __m256i| {
                let digits = if SIGNED {
                    _mm256_subs_epu8(win, zero)
                } else {
                    _mm256_sub_epi8(win, bias)
                };
                let d = _mm256_shuffle_epi8(digits, rows);
                let g = _mm256_madd_epi16(_mm256_maddubs_epi16(d, w1), w2);
                if !SIGNED {
                    return g;
                }
                let head = _mm256_and_si256(_mm256_shuffle_epi32::<0>(win), _mm256_set1_epi32(255));
                let sgn = _mm256_sub_epi32(head, _mm256_set1_epi32(i32::from(b'0') - 1));
                _mm256_sign_epi32(g, sgn)
            };
            let combine = |g: [__m256i; 4]| {
                let pack =
                    |a, b| _mm256_castsi256_ps(_mm256_madd_epi16(_mm256_packs_epi32(a, b), w3));
                let (h01, h23) = (pack(g[0], g[1]), pack(g[2], g[3]));
                let hi = _mm256_castps_si256(_mm256_shuffle_ps::<0x88>(h01, h23));
                let lo = _mm256_castps_si256(_mm256_shuffle_ps::<0xdd>(h01, h23));
                _mm256_add_epi32(_mm256_mullo_epi32(hi, c1e8), lo)
            };
            let (mut prefix, stride) = (0usize, sep32(p).trailing_zeros() as usize + 1);
            if (2..=11 + usize::from(SIGNED)).contains(&stride) {
                // Subtraction sets the high bit for separators. Flip it at each
                // expected separator so any misplaced one leaves a high bit set.
                let mask = ((1u32 << stride) - 1) * 0x0001_0001;
                let flip = 1u128 << (8 * stride - 1);
                let flip = _mm256_broadcastsi128_si256(ld(ptr::from_ref(&flip).cast()));
                let bias = _mm256_xor_si256(if SIGNED { sp } else { zero }, flip);
                let row = _mm256_broadcastsi128_si256(ld(sh.add(stride - 1)));
                // Even on a mismatch, 48 tokens and the padding cover 7 * 12 + 16 bytes.
                while left_n >= 48 {
                    let mut bad = _mm256_setzero_si256();
                    let g = std::array::from_fn(|i| {
                        let win =
                            _mm256_set_m128i(ld(p.add((i + 4) * stride)), ld(p.add(i * stride)));
                        bad = _mm256_or_si256(bad, _mm256_sub_epi8(win, bias));
                        parse_pair(win, row, bias)
                    });
                    if _mm256_movemask_epi8(bad) as u32 & mask != 0 {
                        break;
                    }
                    _mm256_storeu_si256(dst.cast(), combine(g));
                    (p, dst, prefix, left_n) =
                        (p.add(8 * stride), dst.add(8), prefix + 8, left_n - 8);
                }
                if left_n < DECIMAL_BATCH {
                    return (p, prefix);
                }
            }
            let chunk = (1 << 16).min(2 * (left_n - 64)) & !3;
            let (st, cap) = (chunk / 4, chunk / 8 + 16);
            let after_sep = |mut q: *const u8| loop {
                let m = sep32(q);
                if m != 0 {
                    return q.add(m.trailing_zeros() as usize + 1);
                }
                q = q.add(32);
            };
            let mut s: [_; 4] =
                std::array::from_fn(|k| if k == 0 { p } else { after_sep(p.add(k * st)) });
            let end = [s[1], s[2], s[3], after_sep(p.add(chunk))];
            let (out, mut done): ([*mut u32; 4], usize) =
                (std::array::from_fn(|k| dst.add(k * cap)), 0);
            let two = |cur: &mut *const u8| {
                let bytes = _mm256_loadu_si256((*cur).cast());
                let sep = _mm256_movemask_epi8(_mm256_cmpgt_epi8(sp, bytes)) as u32;
                let rem = sep & sep.wrapping_sub(1);
                let (f, sec) = (sep.trailing_zeros() as usize, rem.trailing_zeros() as usize);
                let rows = _mm256_set_m128i(ld(sh.add(sec - f - 1)), ld(sh.add(f)));
                let hi = ld((*cur).add(f + 1));
                *cur = (*cur).add(sec + 1);
                parse_pair(_mm256_inserti128_si256::<1>(bytes, hi), rows, zero)
            };
            let step = 22 + 2 * isize::from(SIGNED);
            loop {
                let left = (0..4).map(|k| end[k].offset_from(s[k])).min().unwrap();
                if left < 33 {
                    break;
                }
                for _ in 0..(left - 32) / step + 1 {
                    let gs = std::array::from_fn(|k| two(&mut s[k]));
                    let lanes: [i64; 4] =
                        std::mem::transmute(_mm256_permutevar8x32_epi32(combine(gs), perm));
                    for k in 0..4 {
                        out[k].add(done).cast::<i64>().write_unaligned(lanes[k]);
                    }
                    done += 2;
                }
            }
            let (mut total, sp128, z128) =
                (0, _mm256_castsi256_si128(sp), _mm256_castsi256_si128(zero));
            for k in 0..4 {
                let (mut cur, mut len_k) = (s[k], done);
                while cur < end[k] {
                    let win = _mm_loadu_si128(cur.cast());
                    let m = _mm_movemask_epi8(_mm_cmpgt_epi8(sp128, win)) as u32;
                    let l = m.trailing_zeros() as usize;
                    let d = _mm_shuffle_epi8(
                        _mm_subs_epu8(win, z128),
                        _mm_loadu_si128(sh.add(l).cast()),
                    );
                    let u = reduce_digits::<true>(d) as u32;
                    let v = if SIGNED && *cur == b'-' {
                        u.wrapping_neg()
                    } else {
                        u
                    };
                    out[k].add(len_k).write(v);
                    (len_k, cur) = (len_k + 1, cur.add(l + 1));
                }
                if k != 0 {
                    ptr::copy(out[k], dst.add(total), len_k);
                }
                total += len_k;
            }
            (end[3], prefix + total)
        }
    }

    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2,bmi1")]
    unsafe fn fill_wide_decimals_avx2<const SIGNED: bool>(
        &mut self,
        dst: *mut u64,
        count: usize,
    ) -> usize {
        use std::arch::x86_64::*;
        unsafe {
            let mut written = 0usize;
            while written < count && self.ptr < self.safe_start {
                let v = if SIGNED {
                    self.i64() as u64
                } else {
                    self.u64()
                };
                dst.add(written).write(v);
                written += 1;
            }
            if count - written < 2 || self.ptr >= self.safe_end {
                return written;
            }
            let sp = _mm256_set1_epi8(33);
            let sep32 = |w: *const u8| {
                _mm256_movemask_epi8(_mm256_cmpgt_epi8(sp, _mm256_load_si256(w.cast()))) as u32
            };
            let sep64 = |w: *const u8| u64::from(sep32(w)) | (u64::from(sep32(w.add(32))) << 32);
            let mut cur = self.ptr;
            let mut win = cur.map_addr(|a| a & !63);
            let mut mask = sep64(win) & (!0u64 << (cur.addr() & 63));
            let safe_last = self.safe_last;
            let mut next_tok = |cur: &mut *const u8| -> Option<(*const u8, usize, bool)> {
                let neg = SIGNED && **cur == b'-';
                let start = (*cur).add(usize::from(neg));
                while mask == 0 {
                    if win >= safe_last {
                        return None;
                    }
                    win = win.add(64);
                    mask = sep64(win);
                }
                let e = win.add(mask.trailing_zeros() as usize);
                mask &= mask - 1;
                *cur = e.add(1);
                Some((e, e.offset_from(start) as usize, neg))
            };
            let limit = count - 1;
            while written < limit {
                let saved = cur;
                let (Some((e0, l0, n0)), Some((e1, l1, n1))) =
                    (next_tok(&mut cur), next_tok(&mut cur))
                else {
                    cur = saved;
                    break;
                };
                let v0 = parse20_avx2(e0, l0);
                let v1 = parse20_avx2(e1, l1);
                if SIGNED {
                    let apply_sign =
                        |neg, v: u64| std::hint::select_unpredictable(neg, v.wrapping_neg(), v);
                    dst.add(written).write(apply_sign(n0, v0));
                    dst.add(written + 1).write(apply_sign(n1, v1));
                } else {
                    dst.add(written).write(v0);
                    dst.add(written + 1).write(v1);
                }
                written += 2;
            }
            self.ptr = cur;
            self.invalidate_mask();
            written
        }
    }

    #[inline]
    pub unsafe fn byte(&mut self) -> u8 {
        unsafe {
            let c = *self.ptr;
            self.ptr = self.ptr.add(2);
            self.invalidate_mask();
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
            #[cfg(target_arch = "x86_64")]
            {
                let (m, w) = (self.sep_mask, self.block);
                let (cand, first_mask) = if m != 0 {
                    let bit = m.trailing_zeros();
                    let e = w.add(bit as usize);
                    if (*e).is_ascii_whitespace() {
                        (self.sep_mask, self.ptr) = (m & (m - 1), e.add(1));
                        return std::slice::from_raw_parts(start, e.offset_from(start) as usize);
                    }
                    p = e.add(1);
                    if bit == 63 {
                        (w.add(64), !0u64)
                    } else {
                        (w, !0u64 << (bit + 1))
                    }
                } else if w < self.safe_last {
                    p = w.add(64);
                    (p, !0u64)
                } else if start >= self.safe_start && start < self.safe_end {
                    (start.map_addr(|a| a & !63), !0u64 << (start.addr() & 63))
                } else {
                    let next = start.map_addr(|a| (a.saturating_add(63) & !63).max(a));
                    (next, !0u64)
                };
                if cand <= self.safe_last && self.end.offset_from(cand) >= 64 {
                    if p < cand
                        && let Some(i) = std::slice::from_raw_parts(p, cand.offset_from(p) as usize)
                            .iter()
                            .position(u8::is_ascii_whitespace)
                    {
                        let e = p.add(i);
                        self.ptr = e.add(1);
                        return std::slice::from_raw_parts(start, e.offset_from(start) as usize);
                    }
                    let limit = self.end.sub(64).min(self.safe_last);
                    let (rw, rm) = if is_x86_feature_detected!("avx2") {
                        scan_ws_blocks_avx2(cand, limit, first_mask)
                    } else {
                        let (mut cw, mut cm) = (cand, sep64_sse2::<true>(cand) & first_mask);
                        while cm == 0 {
                            cw = cw.add(64);
                            if cw > limit {
                                break;
                            }
                            cm = sep64_sse2::<true>(cw);
                        }
                        (cw, cm)
                    };
                    if rm != 0 {
                        let e = rw.add(rm.trailing_zeros() as usize);
                        (self.block, self.sep_mask, self.ptr) = (rw, rm & (rm - 1), e.add(1));
                        return std::slice::from_raw_parts(start, e.offset_from(start) as usize);
                    }
                    p = rw;
                }
            }
            while !(*p).is_ascii_whitespace() {
                p = p.add(1);
            }
            self.ptr = p.add(1);
            self.invalidate_mask();
            std::slice::from_raw_parts(start, p.offset_from(start) as usize)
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
    const PAD: usize = 64;

    /// # Safety
    /// Every scan must satisfy [`FastInput`]'s token requirements, including UTF-8.
    pub unsafe fn new(reader: R) -> Self {
        let buffer = vec![b' '; Self::PAD + (1 << 16) + Self::PAD];
        let base = buffer.as_ptr();
        let input = unsafe {
            let data = base.add(Self::PAD);
            FastInput::from_raw(base, data, data, base.add(buffer.len()))
        };
        Self {
            reader,
            buffer,
            input,
            filled: Self::PAD,
            eof: false,
        }
    }

    fn set_input(&mut self, valid_end: usize, alloc_len: usize) {
        let base = self.buffer.as_ptr();
        self.input = unsafe {
            FastInput::from_raw(
                base,
                base.add(Self::PAD),
                base.add(valid_end),
                base.add(alloc_len),
            )
        };
    }

    #[cold]
    fn refill(&mut self) -> bool {
        if self.eof {
            return false;
        }
        let position = unsafe { self.input.ptr.offset_from(self.buffer.as_ptr()) as usize };
        let keep = self.filled - position;
        self.buffer.copy_within(position..self.filled, Self::PAD);
        self.filled = Self::PAD + keep;
        self.set_input(Self::PAD, self.buffer.len());
        loop {
            if self.filled == self.buffer.len() - Self::PAD {
                let data_len = self.filled - Self::PAD;
                self.buffer.resize(2 * (Self::PAD + data_len), b' ');
                self.set_input(Self::PAD, self.buffer.len());
            }
            let (start, end) = (self.filled, self.buffer.len() - Self::PAD);
            match self.reader.read(&mut self.buffer[start..end]) {
                Ok(0) => {
                    self.eof = true;
                    if self.filled != Self::PAD {
                        self.buffer[self.filled] = b' ';
                        self.filled += 1;
                    }
                }
                Ok(n) => self.filled += n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(e) => panic!("io error: {e}"),
            }
            let (prefix, chunks) = self.buffer[start..self.filled].as_rchunks();
            let scan_end = prefix.len()
                + 8 * chunks
                    .iter()
                    .rposition(|&chunk| low_byte_mask(u64::from_le_bytes(chunk)) != 0)
                    .map_or(0, |i| i + 1);
            if let Some(pos) = self.buffer[start..start + scan_end]
                .iter()
                .rposition(u8::is_ascii_whitespace)
            {
                self.buffer[self.filled..self.filled + Self::PAD].fill(b' ');
                self.set_input(start + pos + 1, self.filled + Self::PAD);
                return true;
            }
            if self.eof {
                self.set_input(Self::PAD, self.buffer.len());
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

#[inline(always)]
fn skip4(g: usize) -> usize {
    usize::from(g < 10) + usize::from(g < 100) + usize::from(g < 1000)
}

#[inline(always)]
unsafe fn write_first4(p: *mut u8, g: usize) -> *mut u8 {
    unsafe {
        let skip = skip4(g);
        p.cast::<u32>()
            .write_unaligned((*DIGIT4.0.as_ptr().add(g)).to_le() >> (8 * skip));
        p.add(4 - skip)
    }
}

#[inline(always)]
unsafe fn pack8(v: u32) -> u64 {
    let d4 = DIGIT4.0.as_ptr();
    let q = v / 10_000;
    unsafe {
        u64::from(*d4.add(q as usize)) | (u64::from(*d4.add((v - q * 10_000) as usize)) << 32)
    }
}

#[inline(always)]
unsafe fn write_first8(p: *mut u8, v: u32) -> *mut u8 {
    // SAFETY: caller guarantees v < 100_000_000 and eight writable bytes at p.
    unsafe {
        let digits = pack8(v);
        // The last byte always differs, so zero keeps its final digit.
        let shift = (digits ^ u64::from_le_bytes(*b"0000000\0")).trailing_zeros() & !7;
        p.cast::<u64>().write_unaligned(digits >> shift);
        p.add(8 - shift as usize / 8)
    }
}

#[inline(always)]
unsafe fn write_u32_raw(mut p: *mut u8, x: u32) -> *mut u8 {
    unsafe {
        if x < 100_000_000 {
            return write_first8(p, x);
        }
        let q = x / 100_000_000;
        p = write_first4(p, q as usize);
        p.cast::<u64>().write_unaligned(pack8(x - q * 100_000_000));
        p.add(8)
    }
}

#[inline(always)]
unsafe fn write_word32<const SIGNED: bool>(mut p: *mut u8, value: u32) -> *mut u8 {
    unsafe {
        let magnitude = if SIGNED {
            *p = b'-';
            p = p.add(usize::from((value as i32) < 0));
            (value as i32).unsigned_abs()
        } else {
            value
        };
        write_u32_raw(p, magnitude)
    }
}

#[inline(always)]
unsafe fn write_tail16(p: *mut u8, hi: u64, lo: u64) -> *mut u8 {
    unsafe {
        let d4 = DIGIT4.0.as_ptr();
        let (hi, lo) = (hi as u32, lo as u32);
        let (qh, ql) = (hi / 10_000, lo / 10_000);
        p.cast::<u32>().write_unaligned(*d4.add(qh as usize));
        p.add(4)
            .cast::<u32>()
            .write_unaligned(*d4.add((hi - qh * 10_000) as usize));
        p.add(8).cast::<u32>().write_unaligned(*d4.add(ql as usize));
        p.add(12)
            .cast::<u32>()
            .write_unaligned(*d4.add((lo - ql * 10_000) as usize));
        p.add(16)
    }
}

#[inline(always)]
unsafe fn write_u64_raw(mut p: *mut u8, x: u64) -> *mut u8 {
    unsafe {
        if x < 10_000 {
            return write_first4(p, x as usize);
        }
        if x < 10_000_000_000_000_000 {
            let hi = (x / 100_000_000) as u32;
            let lo = (x - u64::from(hi) * 100_000_000) as u32;
            let has_hi = hi != 0;
            let head = std::hint::select_unpredictable(has_hi, hi, lo);
            p = write_first8(p, head);
            p.cast::<u64>().write_unaligned(pack8(lo));
            return p.add(usize::from(has_hi) * 8);
        }
        let (hi, top) = (x / 100_000_000, x / 10_000_000_000_000_000);
        p = write_first4(p, top as usize);
        write_tail16(p, hi - top * 100_000_000, x - hi * 100_000_000)
    }
}

#[inline(always)]
unsafe fn write_19_raw(p: *mut u8, x: u64) -> *mut u8 {
    unsafe {
        let (hi, top) = (x / 100_000_000, x / 10_000_000_000_000_000);
        let d = *DIGIT4.0.as_ptr().add(top as usize) >> 8;
        p.cast::<u32>().write_unaligned(d);
        write_tail16(p.add(3), hi - top * 100_000_000, x - hi * 100_000_000)
    }
}

#[inline]
unsafe fn write_u128_raw(mut p: *mut u8, x: u128) -> *mut u8 {
    const BASE: u128 = 10_000_000_000_000_000_000;
    unsafe {
        if x <= u128::from(u64::MAX) {
            return write_u64_raw(p, x as u64);
        }
        let (q, r) = divmod_1e19(x);
        if q <= u128::from(u64::MAX) {
            p = write_u64_raw(p, q as u64);
            write_19_raw(p, r)
        } else {
            let lead = 1 + u8::from(q >= 2 * BASE) + u8::from(q >= 3 * BASE);
            let r2 = (q - u128::from(lead) * BASE) as u64;
            *p = b'0' + lead;
            p = write_19_raw(p.add(1), r2);
            write_19_raw(p, r)
        }
    }
}

#[cfg(target_arch = "x86_64")]
#[inline]
#[target_feature(enable = "avx2")]
fn divide_avx2<const MAGIC: i64, const SHIFT: i32>(
    x: std::arch::x86_64::__m256i,
) -> std::arch::x86_64::__m256i {
    use std::arch::x86_64::*;
    let m = _mm256_set1_epi64x(MAGIC);
    let even = _mm256_srli_epi64::<SHIFT>(_mm256_mul_epu32(x, m));
    let odd = _mm256_srli_epi64::<SHIFT>(_mm256_mul_epu32(_mm256_srli_epi64::<32>(x), m));
    _mm256_blend_epi32::<0xaa>(even, _mm256_slli_epi64::<32>(odd))
}

#[cfg(target_arch = "x86_64")]
#[inline]
#[target_feature(enable = "avx2")]
fn two_digits_avx2(v: std::arch::x86_64::__m256i) -> std::arch::x86_64::__m256i {
    use std::arch::x86_64::*;
    let tens = _mm256_mulhi_epu16(v, _mm256_set1_epi16(6554));
    _mm256_sub_epi16(
        _mm256_slli_epi16::<8>(v),
        _mm256_mullo_epi16(tens, _mm256_set1_epi16(2559)),
    )
}

#[cfg(target_arch = "x86_64")]
#[inline]
#[target_feature(enable = "avx2")]
unsafe fn format8_avx2<const SIGNED: bool>(
    mut p: *mut u8,
    raw: std::arch::x86_64::__m256i,
    sep: u8,
) -> *mut u8 {
    use std::arch::x86_64::*;
    let neg = if SIGNED {
        _mm256_movemask_ps(_mm256_castsi256_ps(raw)) as u32
    } else {
        0
    };
    let v = if SIGNED { _mm256_abs_epi32(raw) } else { raw };
    let flipped = _mm256_xor_si256(v, _mm256_set1_epi32(i32::MIN));
    const PWS: [u32; 9] = [
        10,
        100,
        1_000,
        10_000,
        100_000,
        1_000_000,
        10_000_000,
        100_000_000,
        1_000_000_000,
    ];
    let mut n = _mm256_set1_epi32(1);
    for pw in PWS {
        let th = _mm256_set1_epi32(((pw - 1) ^ 0x8000_0000) as i32);
        n = _mm256_sub_epi32(n, _mm256_cmpgt_epi32(flipped, th));
    }
    let nb = _mm256_packus_epi16(_mm256_packus_epi32(n, n), n);
    let lo_c = _mm256_extract_epi32::<0>(nb) as u32 as u64;
    let hi_c = _mm256_extract_epi32::<4>(nb) as u32 as u64;
    let counts = lo_c | (hi_c << 32);

    let vp = _mm256_permutevar8x32_epi32(v, _mm256_setr_epi32(0, 2, 4, 6, 1, 3, 5, 7));
    let top = divide_avx2::<1_441_151_881, 57>(vp);
    // Compute both quotients independently. The top group has at most two digits.
    let upper = divide_avx2::<3_518_437_209, 45>(vp);
    let low = _mm256_sub_epi32(vp, _mm256_mullo_epi32(upper, _mm256_set1_epi32(10_000)));
    let high = _mm256_sub_epi32(upper, _mm256_madd_epi16(top, _mm256_set1_epi32(10_000)));
    let quad = |g| {
        let h = _mm256_srli_epi16::<3>(_mm256_mulhi_epu16(g, _mm256_set1_epi16(5243)));
        let l = _mm256_sub_epi16(g, _mm256_mullo_epi16(h, _mm256_set1_epi16(100)));
        let d = two_digits_avx2(_mm256_or_si256(h, _mm256_slli_epi32::<16>(l)));
        _mm256_or_si256(d, _mm256_set1_epi8(b'0' as i8))
    };
    let t = _mm256_or_si256(
        _mm256_slli_epi32::<16>(two_digits_avx2(top)),
        _mm256_set1_epi8(b'0' as i8),
    );
    let (h, l) = (quad(high), quad(low));
    let s = _mm256_set1_epi32(i32::from(sep));
    let (th_lo, th_hi) = (_mm256_unpacklo_epi32(t, h), _mm256_unpackhi_epi32(t, h));
    let (ls_lo, ls_hi) = (_mm256_unpacklo_epi32(l, s), _mm256_unpackhi_epi32(l, s));
    let pairs = [
        _mm256_unpacklo_epi64(th_lo, ls_lo),
        _mm256_unpackhi_epi64(th_lo, ls_lo),
        _mm256_unpacklo_epi64(th_hi, ls_hi),
        _mm256_unpackhi_epi64(th_hi, ls_hi),
    ];
    unsafe {
        let sw = SHUF48.0.as_ptr().add(16);
        let mut put = |lane: __m128i, len: usize, bit: u32| {
            if SIGNED {
                *p = b'-';
                p = p.add((bit & 1) as usize);
            }
            _mm_storeu_si128(p.cast(), lane);
            p = p.add(len + 1);
        };
        for (idx, w) in pairs.into_iter().enumerate() {
            let i = 2 * idx;
            let n0 = ((counts >> (8 * i)) & 0xff) as usize;
            let n1 = ((counts >> (8 * (i + 1))) & 0xff) as usize;
            let sh = _mm256_set_m128i(
                _mm_loadu_si128(sw.add(12 - n1).cast()),
                _mm_loadu_si128(sw.add(12 - n0).cast()),
            );
            let shifted = _mm256_shuffle_epi8(w, sh);
            put(_mm256_castsi256_si128(shifted), n0, neg >> i);
            put(_mm256_extracti128_si256::<1>(shifted), n1, neg >> (i + 1));
        }
    }
    p
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn integer_words_avx2<W: Write, const BYTES: usize, const PADDED: bool>(
    out: &mut FastOutput<W>,
    blocks: &[[u32; 8]],
) {
    use std::arch::x86_64::*;
    #[inline]
    #[target_feature(enable = "avx2")]
    unsafe fn fields<const BYTES: usize, const PADDED: bool>(p: *const u32) -> [__m256i; 3] {
        let bits = unsafe { _mm256_loadu_si256(p.cast()) };
        let signs = _mm256_srai_epi32::<31>(bits);
        let values = if BYTES == 12 {
            _mm256_abs_epi32(bits)
        } else {
            bits
        };
        let high = divide_avx2::<1_374_389_535, 37>(values);
        let top = divide_avx2::<1_125_899_907, 50>(values);
        let c = _mm256_set1_epi32(1 - 10_000 * 65_536);
        let halves = _mm256_add_epi32(_mm256_slli_epi32::<16>(high), _mm256_mullo_epi32(top, c));
        // Keep the narrow multiply on toolchains that widen it around the shift.
        let h_mul: __m256i;
        unsafe {
            std::arch::asm!(
                "vpmulhuw {high}, {halves}, {magic}",
                high = lateout(ymm_reg) h_mul,
                halves = in(ymm_reg) halves,
                magic = in(ymm_reg) _mm256_set1_epi16(5243),
                options(pure, nomem, nostack, preserves_flags),
            );
        }
        let hundreds = _mm256_srli_epi16::<3>(h_mul);
        let rest = _mm256_sub_epi16(halves, _mm256_mullo_epi16(hundreds, _mm256_set1_epi16(100)));
        let space = _mm256_set1_epi8(b' ' as i8);
        let neg_prefix = _mm256_cmpgt_epi32(_mm256_set1_epi32(-9), bits);
        let ascii = |groups, negative| {
            let d = two_digits_avx2(groups);
            let out = _mm256_or_si256(d, _mm256_set1_epi8(b'0' as i8));
            if PADDED {
                // Subtracting one propagates through every leading zero byte.
                let lead = _mm256_xor_si256(d, _mm256_sub_epi64(d, _mm256_set1_epi64x(1)));
                let out = _mm256_blendv_epi8(out, space, lead);
                if BYTES == 12 {
                    let next = _mm256_srli_epi64::<8>(lead);
                    let sign = _mm256_andnot_si256(next, _mm256_and_si256(lead, negative));
                    _mm256_blendv_epi8(out, _mm256_set1_epi8(b'-' as i8), sign)
                } else {
                    out
                }
            } else {
                out
            }
        };
        let rem = _mm256_sub_epi32(values, _mm256_mullo_epi32(high, _mm256_set1_epi32(100)));
        let mut tail = _mm256_or_si256(two_digits_avx2(rem), _mm256_set1_epi32(0x20_3030));
        if PADDED {
            let tiny = _mm256_cmpeq_epi32(_mm256_min_epu32(values, _mm256_set1_epi32(9)), values);
            tail = _mm256_sub_epi32(tail, _mm256_and_si256(tiny, _mm256_set1_epi32(16)));
        }
        if BYTES == 12 {
            // A one-digit magnitude puts the sign in the tail. A ten-digit magnitude
            // puts it before the prefix, which the shuffle takes from the tail's high byte.
            let tiny = _mm256_cmpgt_epi32(bits, _mm256_set1_epi32(-10));
            let big = _mm256_cmpgt_epi32(_mm256_set1_epi32(-999_999_999), bits);
            let dash = i32::from(b' ' ^ b'-');
            tail = _mm256_or_si256(tail, _mm256_set1_epi32(0x2000_0000));
            tail = _mm256_or_si256(
                tail,
                _mm256_and_si256(_mm256_and_si256(tiny, signs), _mm256_set1_epi32(dash)),
            );
            tail = _mm256_or_si256(tail, _mm256_and_si256(big, _mm256_set1_epi32(dash << 24)));
        }
        let lo = ascii(
            _mm256_unpacklo_epi16(hundreds, rest),
            _mm256_unpacklo_epi32(neg_prefix, neg_prefix),
        );
        let hi = ascii(
            _mm256_unpackhi_epi16(hundreds, rest),
            _mm256_unpackhi_epi32(neg_prefix, neg_prefix),
        );
        [lo, hi, tail]
    }
    const fn mask<const BYTES: usize>(chunk: usize, source: usize) -> [u8; 32] {
        let (mut m, mut i) = ([128; 32], 0);
        while i < 32 {
            let pos = chunk * 16 + i % 16;
            let (f, off) = (pos / BYTES, pos % BYTES);
            let d = if BYTES == 12 && off == 0 {
                11
            } else {
                off + 11 - BYTES
            };
            if f < 4 && (if d < 8 { f / 2 } else { 2 }) == source {
                m[i] = (if d < 8 { f % 2 * 8 + d } else { f * 4 + d - 8 }) as u8;
            }
            i += 1;
        }
        m
    }
    #[inline]
    #[target_feature(enable = "avx2")]
    unsafe fn store8<const BYTES: usize>(p: *mut u8, [lo, hi, tail]: [__m256i; 3]) {
        macro_rules! ch {
            ($n:literal) => {{
                let sh = |v, m| {
                    _mm256_shuffle_epi8(v, unsafe { std::mem::transmute::<[u8; 32], __m256i>(m) })
                };
                let a = _mm256_or_si256(
                    sh(lo, const { mask::<BYTES>($n, 0) }),
                    sh(hi, const { mask::<BYTES>($n, 1) }),
                );
                _mm256_or_si256(a, sh(tail, const { mask::<BYTES>($n, 2) }))
            }};
        }
        let chunks = [ch!(0), ch!(1), ch!(2)];
        let half = 4 * BYTES;
        let used = &chunks[..half.div_ceil(16)];
        unsafe {
            if half >= 16 {
                for (i, &c) in used.iter().enumerate().rev() {
                    _mm256_storeu_si256(p.add(half - 16 + 16 * i).cast(), c);
                }
            } else {
                _mm_storeu_si128(p.add(half).cast(), _mm256_extracti128_si256::<1>(used[0]));
            }
            for (i, &c) in used.iter().enumerate() {
                let low = _mm256_castsi256_si128(c);
                let len = (half - 16 * i).min(16);
                ptr::copy_nonoverlapping((&raw const low).cast::<u8>(), p.add(16 * i), len);
            }
        }
    }
    let (mut p, end, base, stride) = (out.ptr, out.end, out.base, 8 * BYTES);
    unsafe {
        for block in blocks {
            let value = fields::<BYTES, PADDED>(block.as_ptr());
            if p >= end {
                p = flush_full(&mut out.inner, base, end, p);
            }
            store8::<BYTES>(p, value);
            p = p.add(stride);
        }
        out.ptr = p;
    }
}

pub struct FastOutput<W>
where
    W: Write,
{
    base: *mut u8,
    ptr: *mut u8,
    end: *mut u8,
    inner: W,
}

macro_rules! impl_write_int {
    (@u $($ty:ident, $arg:ty, $write:ident, $max:literal);* $(;)?) => {$(
        #[inline(always)]
        pub fn $ty(&mut self, value: $ty) {
            self.ensure_small();
            unsafe {
                let next = $write(self.ptr, value as $arg);
                std::hint::assert_unchecked(next < self.end.add($max));
                self.ptr = next;
            }
        }
    )*};
    (@s $($signed:ident, $unsigned:ident, $write:ident, $max:literal);* $(;)?) => {$(
        #[inline(always)]
        pub fn $signed(&mut self, value: $signed) {
            self.ensure_small();
            unsafe {
                let p = self.ptr;
                *p = b'-';
                let next = $write(p.add(usize::from(value < 0)), value.unsigned_abs() as $unsigned);
                std::hint::assert_unchecked(next < self.end.add($max));
                self.ptr = next;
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
        unsafe {
            let len = self.ptr.offset_from(self.base) as usize;
            let total = self.end.offset_from(self.base) as usize + OUTPUT_SLACK;
            let buf = Box::from_raw(ptr::slice_from_raw_parts_mut(
                self.base.cast::<MaybeUninit<u8>>(),
                total,
            ));
            let bytes = std::slice::from_raw_parts(buf.as_ptr().cast::<u8>(), len);
            let _ = self.inner.write_all(bytes);
        }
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
        let cap = capacity.max(32);
        let len = cap.checked_add(OUTPUT_SLACK).expect("capacity overflow");
        let base = Box::into_raw(Box::<[u8]>::new_uninit_slice(len)).cast::<u8>();
        FastOutput {
            base,
            ptr: base,
            end: unsafe { base.add(cap) },
            inner: writer,
        }
    }

    pub fn flush(&mut self) {
        self.ptr = flush_raw(&mut self.inner, self.base, self.ptr);
        self.inner.flush().unwrap();
    }
    #[inline(always)]
    fn ensure_small(&mut self) {
        unsafe {
            if self.ptr >= self.end {
                self.ptr = flush_full(&mut self.inner, self.base, self.end, self.ptr);
            }
            // A full-buffer write leaves fewer than one buffer's worth of bytes.
            std::hint::assert_unchecked(self.ptr < self.end);
        }
    }
    impl_write_int!(@u
        u8, usize, write_first4, 3;
        u16, u32, write_u32_raw, 5;
        u32, u32, write_u32_raw, 10;
        u64, u64, write_u64_raw, 20;
        u128, u128, write_u128_raw, 39;
    );
    impl_write_int!(@s
        i8, u32, write_u32_raw, 4;
        i16, u32, write_u32_raw, 6;
        i32, u32, write_u32_raw, 11;
        i64, u64, write_u64_raw, 20;
        i128, u128, write_u128_raw, 40;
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

    /// Writes whitespace-delimited values with a space after the last value.
    pub fn words<T: FastPrint>(&mut self, values: &[T]) {
        T::fast_print_words(values, self, b' ', true);
    }

    /// Writes a length-prefixed row. The caller supplies the row terminator.
    #[inline(always)]
    pub fn sized_words<T: FastPrint>(&mut self, values: &[T]) {
        if let [value] = values {
            self.ensure_small();
            unsafe {
                self.ptr
                    .cast::<u16>()
                    .write_unaligned(u16::from_le_bytes(*b"1 "));
                self.ptr = self.ptr.add(2);
            }
            value.fast_print(self);
        } else {
            self.usize(values.len());
            if !values.is_empty() {
                self.byte(b' ');
                self.words(values);
            }
        }
    }

    fn write_sep_loop<T: Copy>(
        &mut self,
        values: &[T],
        sep: u8,
        trailing: bool,
        mut put: impl FnMut(*mut u8, T) -> *mut u8,
    ) {
        let (mut p, end, base) = (self.ptr, self.end, self.base);
        for &v in values {
            if p >= end {
                p = unsafe { flush_full(&mut self.inner, base, end, p) };
            }
            p = put(p, v);
            unsafe {
                *p = sep;
                p = p.add(1);
            }
        }
        self.ptr = if trailing { p } else { unsafe { p.sub(1) } };
    }

    fn write_u32_sep<const SIGNED: bool>(&mut self, values: &[u32], sep: u8, trailing: bool) {
        if values.is_empty() {
            return;
        }
        #[cfg(target_arch = "x86_64")]
        let rest = if values.len() >= 8 && is_x86_feature_detected!("avx2") {
            #[target_feature(enable = "avx2")]
            unsafe fn run<W: Write, const SIGNED: bool>(
                out: &mut FastOutput<W>,
                blocks: &[[u32; 8]],
                sep: u8,
                padded: bool,
            ) {
                use std::arch::x86_64::*;
                if !padded {
                    let (mut p, end, base) = (out.ptr, out.end, out.base);
                    for b in blocks {
                        unsafe {
                            if p >= end {
                                p = flush_full(&mut out.inner, base, end, p);
                            }
                            let raw = _mm256_loadu_si256(b.as_ptr().cast());
                            p = format8_avx2::<SIGNED>(p, raw, sep);
                        }
                    }
                    out.ptr = p;
                    return;
                }
                for group in blocks.chunks(128) {
                    let ptr = group.as_ptr().cast::<u32>();
                    let flat = unsafe { std::slice::from_raw_parts(ptr, group.len() * 8) };
                    let (min, max) = flat
                        .iter()
                        .fold((u32::MAX, 0u32), |(lo, hi), &v| (lo.min(v), hi.max(v)));
                    unsafe {
                        if SIGNED && max > i32::MAX as u32 {
                            integer_words_avx2::<W, 12, true>(out, group);
                        } else if max < 10 {
                            let (mut p, end, base) = (out.ptr, out.end, out.base);
                            let (z, sp) = (_mm_set1_epi8(b'0' as i8), _mm_set1_epi8(b' ' as i8));
                            for b in group {
                                if p >= end {
                                    p = flush_full(&mut out.inner, base, end, p);
                                }
                                let raw = _mm256_loadu_si256(b.as_ptr().cast());
                                let p16 = _mm256_packus_epi32(raw, _mm256_setzero_si256());
                                let lo = _mm256_castsi256_si128(p16);
                                let hi = _mm256_extracti128_si256::<1>(p16);
                                let u = _mm_unpacklo_epi64(lo, hi);
                                let d = _mm_add_epi8(_mm_packus_epi16(u, u), z);
                                _mm_storeu_si128(p.cast(), _mm_unpacklo_epi8(d, sp));
                                p = p.add(16);
                            }
                            out.ptr = p;
                        } else {
                            macro_rules! digits {
                                ($($w:literal => $pw:literal),+) => { match max.ilog10() {
                                    $($w if min >= $pw => integer_words_avx2::<W, { $w + 2 }, false>(out, group),
                                    $w => integer_words_avx2::<W, { $w + 2 }, true>(out, group),)+
                                    _ => unreachable!(),
                                }};
                            }
                            digits!(1 => 10, 2 => 100, 3 => 1_000, 4 => 10_000, 5 => 100_000, 6 => 1_000_000, 7 => 10_000_000, 8 => 100_000_000, 9 => 1_000_000_000);
                        }
                    }
                }
            }
            let (blocks, tail) = values.as_chunks::<8>();
            unsafe { run::<W, SIGNED>(self, blocks, sep, sep == b' ' && trailing) };
            tail
        } else {
            values
        };
        #[cfg(not(target_arch = "x86_64"))]
        let rest = values;
        self.write_sep_loop(rest, sep, trailing, |p, v| unsafe {
            write_word32::<SIGNED>(p, v)
        });
    }

    fn write_u64_sep<const SIGNED: bool>(&mut self, values: &[u64], sep: u8, trailing: bool) {
        if values.is_empty() {
            return;
        }
        if !SIGNED && values.iter().all(|&v| v <= u32::MAX as u64) {
            self.write_sep_loop(values, sep, trailing, |p, v| unsafe {
                write_u32_raw(p, v as u32)
            });
            return;
        }
        self.write_sep_loop(values, sep, trailing, |p, v| unsafe {
            if SIGNED {
                *p = b'-';
                write_u64_raw(
                    p.add(usize::from((v as i64) < 0)),
                    (v as i64).unsigned_abs(),
                )
            } else {
                write_u64_raw(p, v)
            }
        });
    }

    fn write_u64_iter(&mut self, mut iter: impl Iterator<Item = u64>, sep: u8, mut is_head: bool) {
        unsafe {
            loop {
                // A buffer of small integers needs only the four-digit table.
                let (p, wide) = loop {
                    let Some(x) = iter.next() else { return };
                    self.ensure_small();
                    let mut p = self.ptr;
                    if !is_head {
                        *p = sep;
                        p = p.add(1);
                    }
                    is_head = false;
                    if x >= 100_000_000 {
                        break (p, x);
                    }
                    self.ptr = if x < 10_000 {
                        write_first4(p, x as usize)
                    } else {
                        let x = x as u32;
                        let hi = x / 10_000;
                        let p = write_first4(p, hi as usize);
                        p.cast::<u32>()
                            .write_unaligned(*DIGIT4.0.as_ptr().add((x - hi * 10_000) as usize));
                        p.add(4)
                    };
                };
                self.ptr = write_u64_raw(p, wide);
                while self.ptr < self.end {
                    let Some(x) = iter.next() else { return };
                    *self.ptr = sep;
                    self.ptr = write_u64_raw(self.ptr.add(1), x);
                }
            }
        }
    }

    #[inline(always)]
    pub fn byte(&mut self, b: u8) {
        unsafe {
            if self.ptr >= self.end.add(64) {
                self.ptr = flush_full(&mut self.inner, self.base, self.end, self.ptr);
            }
            *self.ptr = b;
            self.ptr = self.ptr.add(1);
        }
    }

    /// Writes the UTF-8 encoding of bytes interpreted as Latin-1 characters.
    pub fn latin1(&mut self, values: impl Iterator<Item = u8>) {
        let mut values = values.fuse();
        let mut block = [MaybeUninit::<u8>::uninit(); 1024];
        loop {
            let mut len = 0;
            for (dst, value) in block.iter_mut().zip(values.by_ref()) {
                dst.write(value);
                len += 1;
            }
            let bytes = unsafe { std::slice::from_raw_parts(block.as_ptr().cast::<u8>(), len) };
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
        let cap = unsafe { self.end.offset_from(self.base) as usize };
        if s.len() > cap {
            self.ptr = flush_raw(&mut self.inner, self.base, self.ptr);
            self.inner.write_all(s).unwrap();
        } else {
            unsafe {
                if self.end.offset_from(self.ptr) < s.len() as isize {
                    self.ptr = flush_raw(&mut self.inner, self.base, self.ptr);
                }
                ptr::copy_nonoverlapping(s.as_ptr(), self.ptr, s.len());
                self.ptr = self.ptr.add(s.len());
            }
        }
    }
}

impl<W: Write> fmt::Write for FastOutput<W> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        self.bytes(s.as_bytes());
        Ok(())
    }
}

macro_rules! impl_fast_print_ints {
    (@body small, $signed:literal, $values:ident, $writer:ident, $sep:ident, $trailing:ident) => {
        let mut wide = [MaybeUninit::<u32>::uninit(); 1024];
        for (idx, chunk) in $values.chunks(1024).enumerate() {
            if !$trailing && idx != 0 { $writer.byte($sep); }
            for (dst, &src) in wide.iter_mut().zip(chunk) {
                dst.write(if $signed { src as i32 as u32 } else { src as u32 });
            }
            let s = unsafe { std::slice::from_raw_parts(wide.as_ptr().cast(), chunk.len()) };
            $writer.write_u32_sep::<$signed>(s, $sep, $trailing);
        }
    };
    (@body word, $signed:literal, $values:ident, $writer:ident, $sep:ident, $trailing:ident) => {
        if size_of::<Self>() == 8 { $writer.write_u64_sep::<$signed>(unsafe { std::slice::from_raw_parts($values.as_ptr().cast(), $values.len()) }, $sep, $trailing); }
        else { $writer.write_u32_sep::<$signed>(unsafe { std::slice::from_raw_parts($values.as_ptr().cast(), $values.len()) }, $sep, $trailing); }
    };
    ($($ty:ident: $kind:ident, $signed:literal);* $(;)?) => {$(
        impl FastPrint for $ty {
            #[inline(always)]
            fn fast_print<W: Write>(&self, writer: &mut FastOutput<W>) { writer.$ty(*self); }
            fn fast_print_words<W: Write>(values: &[Self], writer: &mut FastOutput<W>, sep: u8, trailing: bool) { impl_fast_print_ints!(@body $kind, $signed, values, writer, sep, trailing); }
            #[inline]
            fn fast_print_iter<W: Write>(mut iter: impl Iterator<Item = impl Borrow<Self>>, writer: &mut FastOutput<W>, sep: u8, is_head: bool) {
                const SHORT: usize = 8;
                if size_of::<Self>() <= 4 && iter.size_hint().1.is_some_and(|n| n <= SHORT) {
                    let mut iter = iter.fuse();
                    let Some(first) = iter.next() else { return; };
                    writer.ensure_small();
                    unsafe {
                        let mut p = writer.ptr;
                        if !is_head { *p = sep; p = p.add(1); }
                        p = write_word32::<$signed>(p, *first.borrow() as u32);
                        drop(first);
                        // Bound writes to the buffer slack even when size_hint underestimates.
                        for v in iter.by_ref().take(SHORT - 1) {
                            *p = sep;
                            p = write_word32::<$signed>(p.add(1), *v.borrow() as u32);
                        }
                        writer.ptr = p;
                    }
                    for v in iter { writer.byte(sep); writer.$ty(*v.borrow()); }
                    return;
                }
                if !$signed && size_of::<Self>() == 8 {
                    writer.write_u64_iter(iter.map(|v| *v.borrow() as u64), sep, is_head);
                    return;
                }
                let (mut buf, mut first) = ([MaybeUninit::<Self>::uninit(); 1024], true);
                loop {
                    let mut len = 0;
                    for (slot, v) in buf.iter_mut().zip(iter.by_ref()) { slot.write(*v.borrow()); len += 1; }
                    if len == 0 { return; }
                    if !first || !is_head { writer.byte(sep); }
                    first = false;
                    Self::fast_print_words(unsafe { std::slice::from_raw_parts(buf.as_ptr().cast(), len) }, writer, sep, false);
                    if len < buf.len() { return; }
                }
            }
        }
    )*};
    (@single $($ty:ident)*) => {$(
        impl FastPrint for $ty {
            #[inline(always)]
            fn fast_print<W: Write>(&self, writer: &mut FastOutput<W>) { writer.$ty(*self); }
        }
    )*};
}
impl_fast_print_ints!(
    u8: small, false; u16: small, false; i8: small, true; i16: small, true;
    u32: word, false; i32: word, true; u64: word, false; usize: word, false; i64: word, true; isize: word, true;
);
impl_fast_print_ints!(@single u128 i128);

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
                kani::assume(len == 1 || bytes[start] != b'0');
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
                        " digits without leading zeros, with any ASCII whitespace delimiter and initialized padding, the little-endian SWAR parser returns its value at every byte alignment"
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
    }

    #[test]
    fn test_fill_u32() {
        let mut rng = Xorshift::default();
        let boundaries = integer_boundary_values!(u32);
        for n in [
            0, 1, 7, 8, 9, 255, 256, 257, 543, 544, 545, 65567, 65568, 65569,
        ] {
            for mode in 0..5 {
                let values: Vec<u32> = (0..n)
                    .map(|i| {
                        if matches!(mode, 2 | 4) {
                            match i {
                                0 => 1_000_000_000,
                                1 => u32::MAX,
                                15 if mode == 4 => 999_999_999,
                                _ => rng.random(1_000_000_000..=u32::MAX),
                            }
                        } else if i < boundaries.len() {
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
                    write!(bytes, "{value}").unwrap();
                    bytes.push([b' ', b'\n', b'\t', b'\r', 12][rng.random(0usize..5)]);
                }
                bytes.extend_from_slice(b"-12345 END                 ");
                let mut input = unsafe { FastInput::from_slice(&bytes) };
                let mut actual = vec![u32::MAX; 17 + n];
                unsafe { input.fill_decimals::<false>(actual.as_mut_ptr().add(17), n) };
                assert_eq!(&actual[..17], &[u32::MAX; 17]);
                assert_eq!(&actual[17..], values);
                assert_eq!(unsafe { input.i32() }, -12345);
                assert_eq!(unsafe { input.bytes() }, b"END");
            }
        }
    }

    #[test]
    fn test_fill_i32() {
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
                0 if value == 0 => text.push_str("-0 "),
                0 | 1 => write!(text, "{value} ").unwrap(),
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
            let mut actual = vec![42i32; 3 + n];
            unsafe { input.fill_decimals::<true>(actual.as_mut_ptr().add(3).cast(), n) };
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
            let base = 10i32.pow(width - 1);
            for i in 0..2048 {
                let value = if i / 8 == 86 || i % 337 == 336 {
                    -(base / 10).max(1)
                } else if width == 1 {
                    i % 10
                } else {
                    base + i % 10
                };
                write!(text, "{value} ").unwrap();
            }
            let expected: Vec<i32> = text
                .split_ascii_whitespace()
                .map(|s| s.parse().unwrap())
                .collect();
            text.push_str("42                ");
            let mut input = unsafe { FastInput::from_slice(text.as_bytes()) };
            let mut actual = vec![0i32; expected.len()];
            unsafe { input.fill_decimals::<true>(actual.as_mut_ptr().cast(), expected.len()) };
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
                    out.words(&values[..len]);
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
        // UTF-8/control tokens followed by an integer terminated by zero-padded EOF.
        for pad in 0..80 {
            let mut buf = vec![b'a'; pad];
            buf.extend_from_slice("あいう\x01\x02\x0b\x1f ".as_bytes());
            buf.extend_from_slice(b"123456789012345");
            let end = buf.len();
            buf.resize(end + 128, 0);
            let base = buf.as_ptr();
            let mut reader =
                unsafe { FastInput::from_raw(base, base, base.add(end), base.add(buf.len())) };
            assert_eq!(
                unsafe { reader.bytes() },
                [
                    vec![b'a'; pad].as_slice(),
                    "あいう\x01\x02\x0b\x1f".as_bytes()
                ]
                .concat()
            );
            assert_eq!(unsafe { reader.u64() }, 123456789012345);
        }
        for offset in [0, 1, 7, 31, 63] {
            for len in [0, 1, 31, 63, 64, 65, 127, 128, 129] {
                let mut buf = Aligned([0x0b; 256]);
                let end = offset + len;
                buf.0[end..end + 5].copy_from_slice(b"  42\n");
                let mut reader = unsafe { FastInput::from_slice(&buf.0[offset..]) };
                assert_eq!(unsafe { reader.bytes() }, &buf.0[offset..end]);
                assert_eq!(unsafe { reader.bytes() }, b"");
                assert_eq!(unsafe { reader.u64() }, 42);
            }
        }
    }

    #[test]
    fn test_fill_decimals_output_bounds() {
        for n in [
            255, 256, 257, 544, 545, 1023, 1024, 1025, 32831, 32832, 32833,
        ] {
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
    fn test_fill_wide_decimals_speculative_and_wide() {
        let mut rng = Xorshift::default();
        // Mix narrow chunks (|x| <= 1e9, u <= 1e6), boundary overflow (2^31, 4.2e9), and full-width tokens.
        for &signed in &[false, true] {
            for mode in 0..4 {
                let n = 12_000usize;
                let mut text = String::new();
                let mut expected = Vec::with_capacity(n);
                for i in 0..n {
                    use std::fmt::Write;
                    let v: u64 = match (signed, mode) {
                        (false, 0) => rng.random(0..=1_000_000u64),
                        (false, 1) if i == 9_000 => u64::MAX,
                        (false, 1) if i == 4_500 => 4_200_000_000u64,
                        (false, 1) => rng.random(0..=u64::from(u32::MAX)),
                        (false, 2) => {
                            let d = rng.random(1u32..=20);
                            if d == 20 {
                                rng.random(10u64.pow(19)..=u64::MAX)
                            } else if d == 1 {
                                rng.random(0..10u64)
                            } else {
                                rng.random(10u64.pow(d - 1)..10u64.pow(d))
                            }
                        }
                        (false, _) => rng.random(..),
                        (true, 0) => rng.random(-1_000_000_000i64..=1_000_000_000i64) as u64,
                        (true, 1) if i == 9_000 => i64::MIN as u64,
                        (true, 1) if i == 4_500 => 2_100_000_000i64 as u64,
                        (true, 1) if i == 4_501 => -2_100_000_000i64 as u64,
                        (true, 1) => rng.random(i32::MIN as i64..=i32::MAX as i64) as u64,
                        (true, 2) => {
                            let d = rng.random(1u32..=19);
                            let mag = if d == 19 {
                                rng.random(10u64.pow(18)..=i64::MAX as u64)
                            } else if d == 1 {
                                rng.random(0..10u64)
                            } else {
                                rng.random(10u64.pow(d - 1)..10u64.pow(d))
                            };
                            if rng.rand(2) == 0 {
                                mag.wrapping_neg()
                            } else {
                                mag
                            }
                        }
                        (true, _) => rng.random(..),
                    };
                    if signed {
                        write!(text, "{} ", v as i64).unwrap();
                    } else {
                        write!(text, "{v} ").unwrap();
                    }
                    expected.push(v);
                }
                text.push_str("99                 ");
                let mut input = unsafe { FastInput::from_slice(text.as_bytes()) };
                let mut actual = vec![0u64; n];
                unsafe {
                    if signed {
                        input.fill_wide_decimals::<true>(actual.as_mut_ptr(), n);
                    } else {
                        input.fill_wide_decimals::<false>(actual.as_mut_ptr(), n);
                    }
                }
                assert_eq!(actual, expected, "signed={signed} mode={mode}");
                assert_eq!(unsafe { input.u64() }, 99);
            }
        }
    }

    #[test]
    fn test_write_u64_sep_narrow_boundary() {
        let max = u64::from(u32::MAX);
        for len in [1023, 1024, 1025] {
            for last in [max - 1, max, max + 1] {
                let mut values: Vec<_> = (0..len).map(|i| [0, 1, max][i % 3]).collect();
                values[len - 1] = last;
                let expected: Vec<_> = values.iter().map(u64::to_string).collect();
                for sep in *b", " {
                    for trailing in [false, true] {
                        let mut output = Vec::new();
                        {
                            let mut writer = FastOutput::with_capacity(1, &mut output);
                            writer.write_u64_sep::<false>(&values, sep, trailing);
                        }
                        let actual = std::str::from_utf8(&output).unwrap();
                        assert_eq!(output.last() == Some(&sep), trailing);
                        if sep == b' ' && trailing {
                            assert!(actual.split_ascii_whitespace().eq(&expected));
                        } else {
                            let actual = actual.strip_suffix(char::from(sep)).unwrap_or(actual);
                            assert!(actual.split(char::from(sep)).eq(&expected));
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn test_fast_print_iter_short_hint() {
        use std::fmt::Write as _;

        struct Short<I>(I);
        impl<I: Iterator> Iterator for Short<I> {
            type Item = I::Item;
            fn next(&mut self) -> Option<Self::Item> {
                self.0.next()
            }
            fn size_hint(&self) -> (usize, Option<usize>) {
                (0, Some(8))
            }
        }

        fn check<T>(pattern: &[T])
        where
            T: FastPrint + std::fmt::Display,
        {
            for len in [0, 1, 7, 8, 9, 24] {
                for is_head in [false, true] {
                    let values = pattern.iter().cycle().take(len);
                    let mut expected = "x".repeat(31);
                    for (i, value) in values.clone().enumerate() {
                        if i != 0 || !is_head {
                            expected.push(',');
                        }
                        write!(expected, "{value}").unwrap();
                    }
                    let mut output = Vec::new();
                    {
                        let mut writer = FastOutput::with_capacity(32, &mut output);
                        writer.bytes(&[b'x'; 31]);
                        T::fast_print_iter(Short(values), &mut writer, b',', is_head);
                    }
                    assert_eq!(output, expected.as_bytes());
                }
            }
        }
        check(&[i32::MIN, 0, i32::MAX]);
        check(&[u32::MAX]);
        let mut input = [Some(1), None, Some(2)].into_iter();
        let mut bytes = Vec::new();
        i32::fast_print_iter(
            Short(std::iter::from_fn(|| input.next().flatten())),
            &mut FastOutput::new(&mut bytes),
            b',',
            true,
        );
        assert_eq!(bytes, b"1");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn test_stdin_regular_file() {
        use std::{env, fs, io::Seek, process};

        const CHILD: &str = "COMPETITIVE_TEST_FASTINPUT_STDIN";
        if env::var_os(CHILD).is_some() {
            // SAFETY: this subprocess starts with an untouched regular file containing two integers.
            let mut input = unsafe { FastInput::stdin() };
            assert_eq!(unsafe { (input.u64(), input.u64()) }, (1, 42));
            input.skip_whitespace();
            assert_eq!(input.ptr, input.end);
            return;
        }

        let path = env::temp_dir().join(format!("competitive-fastio-{}", process::id()));
        let mut file = fs::File::create_new(&path).unwrap();
        fs::remove_file(path).unwrap();
        let thread = std::thread::current();
        for len in [5, 4095, 4096, 4097] {
            file.rewind().unwrap();
            let mut bytes = vec![b' '; len];
            bytes[..5].copy_from_slice(b"1 42\n");
            file.write_all(&bytes).unwrap();
            let result = process::Command::new(env::current_exe().unwrap())
                .args(["--exact", thread.name().unwrap()])
                .env(CHILD, "1")
                .stdin(file.try_clone().unwrap())
                .output()
                .unwrap();
            let report = String::from_utf8_lossy(&result.stdout);
            assert!(
                result.status.success() && report.contains("1 passed"),
                "{len} bytes: {report}"
            );
        }
    }

    #[test]
    fn test_u128_output_at_u64_boundary() {
        let max = u128::from(u64::MAX);
        for last in [max, (max + 1) * 10u128.pow(19) - 1] {
            for value in [last - 1, last, last + 1] {
                let mut bytes = Vec::new();
                FastOutput::new(&mut bytes).u128(value);
                assert_eq!(bytes, value.to_string().as_bytes());
            }
        }
    }

    #[test]
    fn test_u64_print_iter() {
        let values = [
            0,
            9,
            10,
            9999,
            10_000,
            10_001,
            99_999_999,
            100_000_000,
            u64::from(u32::MAX) + 1,
            u64::MAX,
            0,
            10_000_000_000_000_000 - 1,
            10_000_000_000_000_000,
            10_000_000_000_000_000 + 1,
            42,
        ];
        for len in 0..=values.len() {
            for head in [false, true] {
                let mut expected = values[..len]
                    .iter()
                    .map(u64::to_string)
                    .collect::<Vec<_>>()
                    .join(",");
                if !head && len != 0 {
                    expected.insert(0, ',');
                }
                let mut writer = FastOutput::with_capacity(32, Vec::new());
                let mut iter = values[..len].iter();
                u64::fast_print_iter(std::iter::from_fn(|| iter.next()), &mut writer, b',', head);
                writer.flush();
                assert_eq!(writer.inner, expected.as_bytes());
            }
        }
    }
}
