use super::{DecimalField, FastInput, Scan, ScanSource, advise_huge_pages};
use std::str::from_utf8_unchecked;

macro_rules! impl_fast_scan_integer {
    ($($ty:ty, $read:ident, $method:ident);* $(;)?) => {$(
        #[inline]
        fn $read(&mut self) -> Option<$ty> {
            Some(unsafe { self.$method() })
        }
    )*};
}

impl ScanSource for FastInput<'_> {
    #[inline]
    fn skip_whitespace(&mut self) {
        self.skip_whitespace();
    }

    #[inline]
    fn next_token(&mut self) -> Option<&str> {
        Some(unsafe { from_utf8_unchecked(self.bytes()) })
    }

    #[inline]
    fn prefers_bulk_scan<T: Scan>(&self, size: usize, width: usize) -> bool {
        let fields = T::LAYOUT
            .u32_token_bounds()
            .map_or(width, |(min, _)| width.saturating_mul(min.max(1)));
        T::LAYOUT.u32_token_bounds() != Some((0, 0))
            && size.saturating_mul(fields) >= DECIMAL_BATCH
            && bulk_simd_enabled()
    }

    fn try_read_decimal_rows<T, const N: usize>(
        &mut self,
        size: usize,
        capacity: usize,
        kind: DecimalField,
        mut decode: impl FnMut([u64; N]) -> T,
    ) -> Option<Vec<T>> {
        if size.saturating_mul(N) < DECIMAL_BATCH || !bulk_simd_enabled() {
            return None;
        }
        macro_rules! rows {
            ($bits:ty, $signed:literal, $number:ty, $fill:ident) => {{
                let mut decode_row = |row: [$bits; N]| decode(row.map(|x| x as $number as u64));
                if size_of::<T>() == size_of::<[$bits; N]>()
                    && align_of::<T>() == align_of::<[$bits; N]>()
                {
                    let mut rows = Vec::<[$bits; N]>::with_capacity(size.max(capacity));
                    advise_huge_pages(&mut rows);
                    unsafe {
                        self.$fill::<$signed>(rows.as_mut_ptr().cast(), size * N);
                        rows.set_len(size);
                    }
                    rows.into_iter().map(decode_row).collect()
                } else {
                    let mut values = Vec::<T>::with_capacity(size.max(capacity));
                    advise_huge_pages(&mut values);
                    if size_of::<T>() >= size_of::<[$bits; N]>()
                        && align_of::<T>() >= align_of::<[$bits; N]>()
                    {
                        // Store raw rows at the tail so widening the prefix never overwrites unread rows.
                        unsafe {
                            let dst = values.as_mut_ptr();
                            let raw = dst.add(size).cast::<[$bits; N]>().sub(size);
                            self.$fill::<$signed>(raw.cast(), size * N);
                            for i in 0..size {
                                let value = decode_row(raw.add(i).read());
                                dst.add(i).write(value);
                            }
                            values.set_len(size);
                        }
                    } else {
                        let chunk_rows =
                            ((if size_of::<$bits>() == 4 { 32768 } else { 4096 }) / N).max(1);
                        let mut scratch = Vec::<[$bits; N]>::with_capacity(size.min(chunk_rows));
                        while values.len() < size {
                            let count = (size - values.len()).min(chunk_rows);
                            unsafe {
                                self.$fill::<$signed>(scratch.as_mut_ptr().cast(), count * N);
                                scratch.set_len(count);
                            }
                            values.extend(scratch.drain(..).map(&mut decode_row));
                        }
                    }
                    values
                }
            }};
        }
        let mut values: Vec<T> = match kind {
            DecimalField::U32 => rows!(u32, false, u32, fill_decimals),
            DecimalField::I32 => rows!(u32, true, i32, fill_decimals),
            DecimalField::U64 => rows!(u64, false, u64, fill_wide_decimals),
            DecimalField::I64 => rows!(u64, true, i64, fill_wide_decimals),
        };
        values.reserve_exact(capacity.saturating_sub(size));
        Some(values)
    }

    fn read_records<T: Scan>(&mut self, size: usize, capacity: usize) -> Vec<T::Output> {
        let mut records = Vec::with_capacity(capacity.max(size));
        if let Some((min, max)) = T::LAYOUT.u32_token_bounds()
            && min != 0
            && !(min == 1 && max == 1 && size_of::<T::Output>() == 1)
            && bulk_simd_enabled()
        {
            let mut words = Vec::<u32>::new();
            while (size - records.len()).saturating_mul(min) >= DECIMAL_BATCH {
                let count = (size - records.len()).saturating_mul(min).min(32768);
                words.reserve(count);
                // Even the shortest possible remaining records contain this many u32 tokens.
                unsafe {
                    self.fill_decimals::<false>(words.as_mut_ptr(), count);
                    words.set_len(count);
                }
                let mut rest = words.iter().copied();
                while rest.len() >= max {
                    // The layout bounds every read, including scans that reject a record.
                    records
                        .push(U32Tokens(|| unsafe { rest.next().unwrap_unchecked() }).scan::<T>());
                }
                while rest.len() != 0 {
                    records.push(
                        U32Tokens(|| rest.next().unwrap_or_else(|| unsafe { self.u32() }))
                            .scan::<T>(),
                    );
                }
                words.clear();
            }
        }
        let rest = size - records.len();
        records.extend(std::iter::repeat_with(|| self.scan::<T>()).take(rest));
        records
    }

    fn batched_iter<T: Scan>(&mut self, size: usize) -> impl ExactSizeIterator<Item = T::Output> {
        if size == 0 {
            self.skip_whitespace();
        }
        if const {
            size_of::<T::Output>() == 0
                || std::mem::needs_drop::<T::Output>()
                || (cfg!(all(target_arch = "x86_64", target_feature = "avx2"))
                    && matches!(T::ROW_FIELD, Some(DecimalField::U64 | DecimalField::I64)))
        } || !self.prefers_bulk_scan::<T>(size, 1)
        {
            return BatchIter::Scalar((0..size).map(move |_| self.scan::<T>()));
        }
        let batch = (65536 / size_of::<T::Output>()).clamp(512, 4096);
        BatchIter::Bulk(BulkIter::<T> {
            input: self,
            remaining: size,
            batch,
            chunk_len: 0,
            saved: std::mem::MaybeUninit::uninit(),
            loaded: Vec::new().into_iter(),
        })
    }

    #[inline]
    fn read_bounded<const SIGNED: bool, const DIGITS: u8>(&mut self) -> Option<u64> {
        Some(unsafe { self.read_bounded_int::<SIGNED, DIGITS>() })
    }

    impl_fast_scan_integer!(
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

const DECIMAL_BATCH: usize = 256;

#[inline]
fn bulk_simd_enabled() -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        is_x86_feature_detected!("avx2")
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        false
    }
}

struct BulkIter<'a, 'input, T: Scan> {
    input: &'a mut FastInput<'input>,
    remaining: usize,
    batch: usize,
    chunk_len: usize,
    saved: std::mem::MaybeUninit<FastInput<'input>>,
    loaded: std::vec::IntoIter<T::Output>,
}

impl<T: Scan> BulkIter<'_, '_, T> {
    #[cold]
    #[inline(never)]
    fn refill(&mut self) -> bool {
        if self.remaining == 0 {
            return false;
        }
        let count = self.remaining.min(self.batch);
        self.remaining -= count;
        self.loaded = Vec::new().into_iter();
        // SAFETY: `FastInput` holds no owned resources and has no `Drop`.
        self.saved.write(unsafe { std::ptr::read(self.input) });
        self.chunk_len = count;
        self.loaded = self.input.scan_vec::<T>(count, count).into_iter();
        true
    }

    #[cold]
    #[inline(never)]
    fn rewind(&mut self) {
        let consumed = self.chunk_len - self.loaded.len();
        // SAFETY: non-empty `loaded` implies `refill` initialized `saved`.
        unsafe {
            const {
                assert!(!std::mem::needs_drop::<FastInput<'_>>());
            }
            std::ptr::write(self.input, self.saved.assume_init_read());
        }
        for _ in 0..consumed {
            let _ = self.input.scan::<T>();
        }
    }
}

impl<T: Scan> Drop for BulkIter<'_, '_, T> {
    #[inline(always)]
    fn drop(&mut self) {
        if self.loaded.len() != 0 {
            self.rewind();
        }
    }
}

impl<T: Scan> Iterator for BulkIter<'_, '_, T> {
    type Item = T::Output;

    #[inline(always)]
    fn next(&mut self) -> Option<T::Output> {
        if let Some(value) = self.loaded.next() {
            return Some(value);
        }
        if self.refill() {
            self.loaded.next()
        } else {
            None
        }
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        let len = self.loaded.len() + self.remaining;
        (len, Some(len))
    }

    #[inline]
    fn fold<Acc, F>(mut self, mut acc: Acc, mut f: F) -> Acc
    where
        F: FnMut(Acc, T::Output) -> Acc,
    {
        loop {
            acc = self.loaded.by_ref().fold(acc, &mut f);
            if !self.refill() {
                return acc;
            }
        }
    }
}

impl<T: Scan> ExactSizeIterator for BulkIter<'_, '_, T> {}

enum BatchIter<'a, 'input, A, T: Scan> {
    Scalar(A),
    Bulk(BulkIter<'a, 'input, T>),
}

impl<T: Scan, A: Iterator<Item = T::Output>> Iterator for BatchIter<'_, '_, A, T> {
    type Item = T::Output;

    #[inline(always)]
    fn next(&mut self) -> Option<T::Output> {
        match self {
            Self::Scalar(iter) => iter.next(),
            Self::Bulk(iter) => iter.next(),
        }
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        match self {
            Self::Scalar(iter) => iter.size_hint(),
            Self::Bulk(iter) => iter.size_hint(),
        }
    }

    #[inline]
    fn fold<Acc, F>(self, init: Acc, f: F) -> Acc
    where
        F: FnMut(Acc, T::Output) -> Acc,
    {
        match self {
            Self::Scalar(iter) => iter.fold(init, f),
            Self::Bulk(iter) => iter.fold(init, f),
        }
    }

    #[inline]
    fn collect<B>(self) -> B
    where
        B: FromIterator<Self::Item>,
    {
        match self {
            Self::Scalar(iter) => iter.collect(),
            bulk @ Self::Bulk(_) => B::from_iter(bulk),
        }
    }
}

impl<T: Scan, A: ExactSizeIterator<Item = T::Output>> ExactSizeIterator
    for BatchIter<'_, '_, A, T>
{
}

struct U32Tokens<F>(F);

impl<F: FnMut() -> u32> ScanSource for U32Tokens<F> {
    fn next_token(&mut self) -> Option<&str> {
        unreachable!("this layout permits only unsigned word reads")
    }

    #[inline]
    fn read_u8(&mut self) -> Option<u8> {
        Some((self.0)() as u8)
    }

    #[inline]
    fn read_u16(&mut self) -> Option<u16> {
        Some((self.0)() as u16)
    }

    #[inline]
    fn read_u32(&mut self) -> Option<u32> {
        Some((self.0)())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::testutil::{integer_boundary_values, sample_usize};
    use crate::tools::{
        BoundedInt, BufferedInput, Bytes, Chars, Scan, ScanLayout, Scanner, SizedCollect, Usize1,
        Xorshift,
    };
    use std::array;

    #[test]
    fn test_integer_tokens() {
        let mut rng = Xorshift::default();
        macro_rules! check {
            ($($ty:ty),* $(,)?) => {$(
                let mut values = integer_boundary_values!($ty);
                values.extend((0..=255).map(|x| x as $ty));
                values.extend((0..512).map(|_| ((rng.rand64() as u128) << 64 | rng.rand64() as u128) as $ty));
                let tokens: Vec<_> = values.iter().map(ToString::to_string).collect();
                for sep in [" ", "\n", "\t", "\x0c"] {
                    let input = format!("{}                 ", tokens.join(sep));
                    let mut scanner = unsafe { FastInput::from_slice(input.as_bytes()) };
                    for &value in &values {
                        assert_eq!(<$ty as Scan>::scan(&mut scanner), Some(value));
                    }
                    let mut scanner = unsafe { BufferedInput::new(input.as_bytes()) };
                    for &value in &values {
                        assert_eq!(<$ty as Scan>::scan(&mut scanner), Some(value));
                    }
                }
            )*};
        }
        check!(
            u8, u16, u32, u64, u128, usize, i8, i16, i32, i64, i128, isize
        );
    }

    #[test]
    fn test_composite_scan() {
        crate::define_enum_scan! {
            enum Query: raw {
                "ADD" => Add { v: Usize1, n: usize, xs: [(i64, u32); n] },
                "END" => End,
            }
        }
        let mut rng = Xorshift::default();
        for _ in 0..1000 {
            let v = rng.random(1..=100usize);
            let n = rng.random(0..=16);
            let xs: Vec<(i64, u32)> = rng.random_iter((.., ..)).take(n).collect();
            let pair: [i32; 2] = array::from_fn(|_| rng.random(..));
            let len = rng.random(0..=16);
            let values: Vec<u64> = rng.random_iter(..).take(len).collect();
            let token: String = (0..rng.random(1..=16))
                .map(|_| char::from_u32(rng.random(0x3041..=0x3096)).unwrap())
                .collect();
            let input = format!(
                "ADD {v} {n} {} {token} {token} {} {} {len} {} END                 ",
                xs.iter()
                    .map(|(a, b)| format!("{a} {b}"))
                    .collect::<Vec<_>>()
                    .join(" "),
                pair[0],
                pair[1],
                values
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join(" ")
            );
            macro_rules! check {
                ($scanner:expr) => {{
                    let mut scanner = $scanner;
                    crate::scan!(scanner, q: Query, bytes: Bytes, chars: Chars, actual_pair: [i32; const 2], actual_values: SizedCollect<u64>);
                    match q {
                        Query::Add { v: actual_v, n: actual_n, xs: actual_xs } => {
                            assert_eq!((actual_v, actual_n, actual_xs), (v - 1, n, xs.clone()));
                        }
                        Query::End => panic!("unexpected query"),
                    }
                    assert_eq!(bytes, token.as_bytes());
                    assert_eq!(chars, token.chars().collect::<Vec<_>>());
                    assert_eq!(actual_pair, pair);
                    assert_eq!(actual_values, values);
                    assert!(matches!(scanner.scan::<Query>(), Query::End));
                }};
            }
            check!(unsafe { FastInput::from_slice(input.as_bytes()) });
            check!(Scanner::new(&input));
            check!(unsafe { BufferedInput::new(input.as_bytes()) });
        }
    }

    #[test]
    fn test_borrowed_tokens() {
        let mut rng = Xorshift::new_with_seed(197283);
        for _ in 0..256 {
            let offset = rng.random(0..64);
            let mut input = "!".repeat(offset);
            let mut tokens = Vec::new();
            for _ in 0..rng.random(1..32) {
                let start = input.len();
                for _ in 0..rng.random(1..256) {
                    let ch = loop {
                        if let Some(ch) = char::from_u32(rng.random(0..0x110000))
                            && !ch.is_ascii_whitespace()
                        {
                            break ch;
                        }
                    };
                    input.push(ch);
                }
                tokens.push(start..input.len());
                input.push([' ', '\t', '\n', '\r', '\x0c'][rng.random(0usize..5)]);
            }
            input.push_str("                ");
            let mut scanner = Scanner::new(&input[offset..]);
            // SAFETY: all fields are valid UTF-8 with one delimiter and 16 padding bytes.
            let mut fast = unsafe { FastInput::from_slice(&input.as_bytes()[offset..]) };
            for (i, range) in tokens.into_iter().enumerate() {
                let expected = &input[range];
                let a = if i % 2 == 0 {
                    crate::scan!(scanner, token: &str);
                    token
                } else {
                    crate::scan_value!(scanner, &str)
                };
                let b = if i % 2 == 0 {
                    crate::scan!(fast, token: &str);
                    token
                } else {
                    crate::scan_value!(fast, &str)
                };
                assert_eq!(a, expected);
                assert_eq!(b, expected);
                assert_eq!(a.as_ptr(), expected.as_ptr());
                assert_eq!(b.as_ptr(), expected.as_ptr());
            }
        }

        struct ChunkedRead<'a> {
            input: &'a [u8],
            width: usize,
            until_error: Option<usize>,
            interrupted: bool,
        }
        impl std::io::Read for ChunkedRead<'_> {
            fn read(&mut self, output: &mut [u8]) -> std::io::Result<usize> {
                self.interrupted = !self.interrupted;
                if self.interrupted {
                    return Err(std::io::ErrorKind::Interrupted.into());
                }
                if self.until_error == Some(0) {
                    self.until_error = None;
                    return Err(std::io::ErrorKind::Other.into());
                }
                let n = output
                    .len()
                    .min(self.width)
                    .min(self.until_error.unwrap_or(usize::MAX));
                let n = self.input.read(&mut output[..n])?;
                if let Some(until_error) = &mut self.until_error {
                    *until_error -= n;
                }
                Ok(n)
            }
        }
        let lengths = sample_usize(&mut rng, 8, 0..=1 << 17, 32)
            .into_iter()
            .chain((1 << 16) - 64..=(1 << 16) + 64)
            .chain([1 << 19, (1 << 19) + 1]);
        for len in lengths {
            let mut token = String::new();
            while token.len() < len {
                let ch = ['a', 'é', 'あ', '😀'][rng.random(0usize..4)];
                token.push(if token.len() + ch.len_utf8() <= len {
                    ch
                } else {
                    'a'
                });
            }
            for whitespace in [false, true] {
                let mut input = if whitespace {
                    " ".repeat(len)
                } else {
                    token.clone()
                };
                if !whitespace && len != 0 {
                    for _ in 0..rng.random(0..=32) {
                        input.push([' ', '\n', '\t', '\r', '\x0c'][rng.random(0usize..5)]);
                        let value: u128 = rng.random(..);
                        input.push_str(&value.to_string());
                    }
                }
                for width in sample_usize(&mut rng, 8, 1..=1 << 16, 16) {
                    let until_error = if width == 1 << 16 && len >= 1 << 16 && !whitespace {
                        Some(if len >= 1 << 19 { 1 << 19 } else { 1 << 16 })
                    } else if rng.rand(4) == 0 {
                        Some(rng.random(0..=input.len()))
                    } else {
                        None
                    };
                    let mut scanner = unsafe {
                        BufferedInput::new(ChunkedRead {
                            input: input.as_bytes(),
                            width,
                            until_error,
                            interrupted: false,
                        })
                    };
                    let mut failed = false;
                    for expected in input.split_ascii_whitespace().map(Some).chain([None, None]) {
                        let actual = loop {
                            let result =
                                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                    scanner.skip_whitespace();
                                    scanner.next_token().map(str::to_owned)
                                }));
                            match result {
                                Ok(token) => break token,
                                Err(_) => {
                                    assert!(until_error.is_some() && !failed);
                                    failed = true;
                                }
                            }
                        };
                        assert_eq!(actual.as_deref(), expected);
                    }
                    assert_eq!(failed, until_error.is_some());
                    assert_eq!(scanner.read_u32(), None);
                }
            }
        }
    }

    #[test]
    fn test_prepare_io() {
        use std::io::Write as _;
        let mut rng = Xorshift::default();
        for n in 0..=32 {
            let values: Vec<_> = (0..n)
                .map(|_| (rng.rand64(), rng.rand64() as i64))
                .collect();
            let mut input = n.to_string();
            if n == 0 {
                input.push('\n');
            }
            let mut expected = Vec::new();
            for &(a, b) in &values {
                input.push_str(&format!("\n{a} {b}"));
                writeln!(expected, "{a} {b}").unwrap();
            }
            input.push_str("\nEND");
            macro_rules! check {
                ($($mode:ident;)?) => {{
                    let mut output = Vec::new();
                    {
                        crate::prepare_io!($($mode;)? input.as_bytes(), &mut output);
                        sc!(len: usize);
                        for (a, b) in sv!([(u64, i64); iter len]) {
                            pp!(@tup (a, b));
                        }
                        sc!(end: &str);
                        assert_eq!(end, "END");
                    }
                    assert_eq!(output, expected);
                }};
            }
            check!();
            check!(buffered;);
        }
    }

    #[test]
    fn test_bulk_vectors() {
        use crate::num::montgomery::MInt998244353 as M;
        use std::io::Write as _;
        let mut rng = Xorshift::default();
        for n in [0, 1, 7, 8, 543, 544, 545, 4097, 65536] {
            let values: Vec<_> = integer_boundary_values!(u32)
                .into_iter()
                .chain(rng.random_iter(0..=u32::MAX))
                .take(n)
                .collect();
            let tokens = values
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(" ");
            let input = format!("{tokens}\n{tokens}\nEND\n");
            let expected: String = values.iter().map(|x| format!("{x} ")).collect();
            macro_rules! check {
                ($($mode:ident;)?) => {{
                    let mut output = Vec::new();
                    {
                        crate::prepare_io!($($mode;)? input.as_bytes(), &mut output);
                        sc!(plain: [u32; n; capacity n + 17], modular: [M; n; capacity n + 17]);
                        sc!(end: &str);
                        assert_eq!(end, "END");
                        assert_eq!(plain, values);
                        assert_eq!(modular, values.iter().copied().map(M::new).collect::<Vec<_>>());
                        assert!(plain.capacity() >= n + 17);
                        assert!(modular.capacity() >= n + 17);
                        pp!(@words plain);
                    }
                    assert!(std::str::from_utf8(&output).unwrap().split_ascii_whitespace().map(|s| s.parse::<u32>().unwrap()).eq(values.iter().copied()));
                }};
            }
            check!();
            check!(buffered;);
            let mut output = Vec::new();
            crate::iter_print!(output, @words values.as_slice());
            assert_eq!(output, format!("{expected}\n").as_bytes());
        }
    }

    #[test]
    fn test_collection_scan() {
        use crate::tools::Collect;
        let mut rng = Xorshift::default();
        for mask in 0..256 {
            let rows: Vec<Vec<_>> = (0..4)
                .map(|i| (0..(mask >> (i * 2)) & 3).map(|_| rng.rand64()).collect())
                .collect();
            let mut input = String::new();
            for row in &rows {
                input.push_str(
                    &row.iter()
                        .map(ToString::to_string)
                        .collect::<Vec<_>>()
                        .join(" "),
                );
                input.push('\n');
            }
            input.push_str("END\n                 ");
            for lazy in [false, true] {
                let mut scanner = unsafe { FastInput::from_slice(input.as_bytes()) };
                for row in &rows {
                    let values = if lazy {
                        crate::scan_value!(scanner, [u64; iter row.len()]).collect::<Vec<_>>()
                    } else {
                        crate::scan_value!(scanner, [u64; row.len()])
                    };
                    assert_eq!(&values, row);
                }
                assert_eq!(scanner.scan::<String>(), "END");
                for _ in 0..32 {
                    assert!(crate::scan_value!(scanner, [u8; 0]).is_empty());
                    assert!(crate::scan_value!(scanner, [u8; const 0]).is_empty());
                    assert!(scanner.scan_vec::<u8>(0, 0).is_empty());
                    assert_eq!(crate::scan_value!(scanner, [u8; iter 0]).count(), 0);
                    assert!(scanner.mscan(Collect::<u8>::new(0)).is_empty());
                }
            }
        }
    }

    #[test]
    fn test_record_vectors() {
        use crate::num::montgomery::MInt998244353 as M;
        use std::fmt::Write;

        crate::define_enum_scan! {
            #[derive(Debug, PartialEq)]
            enum Query: u8 {
                0 => Point { i: u32 }
                1 => Range { l: u32, r: u32, a: M, b: M }
            }
        }
        crate::define_struct_scan! {
            struct Row {
                range: u32,
                first: u32,
                #[when({
                    if range == 0 { return false; }
                    range == 1
                })] last: u32,
                #[when(range != 0)] a: M,
                #[when(range != 0)] b: M,
            }
        }
        assert_eq!(Row::LAYOUT.u32_token_bounds(), Some((2, 5)));
        let mut rng = Xorshift::default();
        for n in [0, 1, 271, 272, 273, 3275, 3276, 3277, 16383, 16384, 16385] {
            for mode in 0..3 {
                let mut input = String::new();
                let mut expected = Vec::new();
                for i in 0..n {
                    let x = rng.rand64() as u32;
                    if mode == 0 || mode == 2 && i % 2 == 0 {
                        writeln!(input, "0 {x}").unwrap();
                        expected.push(Query::Point { i: x });
                    } else {
                        writeln!(input, "1 {i} {x} 0 {x}").unwrap();
                        expected.push(Query::Range {
                            l: i as u32,
                            r: x,
                            a: M::new(0),
                            b: M::new(x),
                        });
                    }
                }
                input.push_str("END\n                 ");
                let mut scanner = unsafe { FastInput::from_slice(input.as_bytes()) };
                assert_eq!(crate::scan_value!(scanner, [Query; n]), expected);
                assert_eq!(scanner.next_token(), Some("END"));
                let mut scanner = unsafe { FastInput::from_slice(input.as_bytes()) };
                {
                    let mut rows = crate::scan_value!(scanner, [Row; iter n]);
                    for (i, query) in expected.into_iter().enumerate() {
                        assert_eq!(rows.len(), n - i);
                        let row = rows.next().unwrap();
                        match query {
                            Query::Point { i } => {
                                assert_eq!((row.range, row.first, row.last), (0, i, 0));
                                assert_eq!((row.a, row.b), Default::default());
                            }
                            Query::Range { l, r, a, b } => {
                                assert_eq!(
                                    (row.range, row.first, row.last, row.a, row.b),
                                    (1, l, r, a, b)
                                );
                            }
                        }
                    }
                    assert!(rows.next().is_none());
                }
                assert_eq!(scanner.next_token(), Some("END"));
            }
        }
        for n in [181, 182, 183, 10923] {
            let mut input = String::new();
            let expected: Vec<_> = (0..n)
                .map(|i| match i % 3 {
                    0 => (0, 0, 0),
                    1 => (u8::MAX, u16::MAX, u32::MAX),
                    _ => (rng.rand64() as u8, rng.rand64() as u16, rng.rand64() as u32),
                })
                .collect();
            for &(a, b, c) in &expected {
                writeln!(input, "{a} {b} {c}").unwrap();
            }
            input.push_str("END\n                 ");
            let mut scanner = unsafe { FastInput::from_slice(input.as_bytes()) };
            assert_eq!(crate::scan_value!(scanner, [(u8, u16, u32); n]), expected);
            assert_eq!(scanner.next_token(), Some("END"));
        }
    }

    #[test]
    fn test_wide_decimal_vectors() {
        use std::fmt::Write;

        let mut rng = Xorshift::default();
        let mut unsigned = Vec::new();
        let mut signed = Vec::new();
        for digits in 17..=20 {
            let lo = 10u64.pow(digits - 1);
            let hi = lo.checked_mul(10).map_or(u64::MAX, |v| v - 1);
            unsigned.extend((0..2048).map(|i| if i % 2 == 0 { lo } else { hi }));
            let magnitude = if digits == 20 { i64::MAX } else { lo as i64 };
            signed.extend((0..2048).map(|i| match i % 4 {
                0 => magnitude,
                1 if digits == 20 => i64::MIN,
                _ => -magnitude,
            }));
        }
        for &(a, b) in &[(i64::MIN, -i64::MAX), (i64::MAX, -999_999_999_999_999_999)] {
            signed.extend((0..2048).map(|i| match i % 513 {
                512 => 0,
                i if i % 2 == 0 => a,
                _ => b,
            }));
        }
        for i in 0..65570 {
            let x = rng.rand64();
            unsigned.push(match (i / 2048) % 4 {
                _ if i % 512 == 511 => u64::MAX,
                0 => x % 10,
                1 => 999_999_999,
                2 => {
                    if i % 2 == 0 {
                        u64::MAX
                    } else {
                        0
                    }
                }
                _ => x,
            });
            signed.push(match (i / 2048) % 4 {
                _ if i % 512 == 511 => i64::MIN,
                0 => -(x as i64 % 10),
                1 => {
                    if i % 2 == 0 {
                        i64::MIN
                    } else {
                        i64::MAX
                    }
                }
                2 => -999_999_999,
                _ => x as i64,
            });
        }
        macro_rules! check {
            ($ty:ty, $values:expr) => {{
                let values = &$values;
                let mut text = String::new();
                for (i, &v) in values.iter().enumerate() {
                    if i % 512 == 511 {
                        writeln!(text, "{v}").unwrap();
                    } else {
                        write!(text, "{v} ").unwrap();
                    }
                }
                text.push_str("END\n                ");
                for n in [0, 1, 47, 48, 49, 511, 512, 513, 543, 544, 545, 575, 576, 577, 1023, 1024, 1025, 32767, 32768, 32769, 65535, 65536, 65537, 65567, 65568, 65569, values.len()] {
                    let mut scanner = unsafe { FastInput::from_slice(text.as_bytes()) };
                    let actual = crate::scan_value!(scanner, [$ty; n; capacity n + 3]);
                    assert!(actual.capacity() >= n + 3);
                    assert_eq!(actual, values[..n]);
                    if n == values.len() {
                        assert_eq!(scanner.next_token(), Some("END"));
                    } else {
                        assert_eq!(scanner.scan::<$ty>(), values[n]);
                    }
                    let mut scanner = unsafe { FastInput::from_slice(text.as_bytes()) };
                    let rows = crate::scan_value!(scanner, [($ty, $ty); n / 2]);
                    assert!(rows.iter().zip(values.chunks_exact(2)).all(|(&v, expected)| v == (expected[0], expected[1])));
                    assert_eq!(rows.len(), n / 2);
                }
            }};
        }
        check!(u64, unsigned);
        check!(i64, signed);
    }

    #[test]
    fn test_bulk_iter_rewind_and_mixed_tuples() {
        use crate::num::montgomery::MInt998244353 as M;
        type UsizeU32 = BoundedInt<usize, { u32::MAX as u128 }>;
        use std::fmt::Write;

        struct First<T>(Option<T>);
        impl<T> FromIterator<T> for First<T> {
            fn from_iter<I: IntoIterator<Item = T>>(iter: I) -> Self {
                Self(iter.into_iter().next())
            }
        }

        let n = 3000usize;
        let expected: Vec<(u64, i64, u32, i32)> = (0..n)
            .map(|i| match i % 4 {
                0 => (u64::MAX, i64::MIN, u32::MAX, i32::MIN),
                1 => (0, i64::MAX, 0, i32::MAX),
                2 => (i as u64, -(i as i64), i as u32, -(i as i32)),
                _ => (1_000_000_000_000 + i as u64, 42, 998_244_352, -1),
            })
            .collect();
        let mut text = String::new();
        for &(a, b, c, d) in &expected {
            writeln!(text, "{a} {b} {c} {d}").unwrap();
        }
        text.push_str("END\n                ");
        for take_k in [0, 1, 7, 511, 512, 513, 1500, n - 1, n] {
            let mut scanner = unsafe { FastInput::from_slice(text.as_bytes()) };
            let got: Vec<_> = crate::scan_value!(scanner, [(u64, i64, u32, i32); iter n])
                .take(take_k)
                .collect();
            assert_eq!(got, expected[..take_k]);
            if take_k < n {
                assert_eq!(scanner.scan::<(u64, i64, u32, i32)>(), expected[take_k]);
            } else {
                assert_eq!(scanner.next_token(), Some("END"));
            }
        }
        for consumed in [0, 512, n - 1, n] {
            let mut scanner = unsafe { FastInput::from_slice(text.as_bytes()) };
            let mut rows = crate::scan_value!(scanner, [(u64, i64, u32, i32); iter n]);
            assert!(
                rows.by_ref()
                    .take(consumed)
                    .eq(expected[..consumed].iter().copied())
            );
            let First(first) = rows.collect();
            assert_eq!(first, expected.get(consumed).copied());
            if let Some(&next) = expected.get(consumed + 1) {
                assert_eq!(scanner.scan::<(u64, i64, u32, i32)>(), next);
            } else {
                assert_eq!(scanner.next_token(), Some("END"));
            }
        }
        // Mixed unsigned/signed narrow and MInt tuple bulk decoding.
        let mut text = String::new();
        let expected2: Vec<(usize, i64, M, u8, i16)> = (0..n)
            .map(|i| {
                (
                    if i % 3 == 0 { u32::MAX as usize } else { i },
                    if i % 2 == 0 {
                        -(i as i64)
                    } else {
                        i64::MAX - i as i64
                    },
                    M::new((i as u32).wrapping_mul(1_000_003)),
                    (i % 256) as u8,
                    if i % 5 == 0 {
                        i16::MIN
                    } else {
                        (i as i16).wrapping_sub(1000)
                    },
                )
            })
            .collect();
        for &(a, b, c, d, e) in &expected2 {
            writeln!(text, "{a} {b} {} {d} {e}", c.inner()).unwrap();
        }
        text.push_str("END\n                ");
        let mut scanner = unsafe { FastInput::from_slice(text.as_bytes()) };
        let got2 = crate::scan_value!(scanner, [(UsizeU32, i64, M, u8, i16); n]);
        assert_eq!(got2, expected2);
        assert_eq!(scanner.next_token(), Some("END"));
        let mut scanner = unsafe { FastInput::from_slice(text.as_bytes()) };
        let mut acc = 0u64;
        for (a, b, c, d, e) in crate::scan_value!(scanner, [(UsizeU32, i64, M, u8, i16); iter n]) {
            acc = acc
                .wrapping_add(a as u64)
                .wrapping_add(b as u64)
                .wrapping_add(u64::from(c.inner()))
                .wrapping_add(u64::from(d))
                .wrapping_add(e as u64);
        }
        let exp_acc = expected2.iter().fold(0u64, |acc, &(a, b, c, d, e)| {
            acc.wrapping_add(a as u64)
                .wrapping_add(b as u64)
                .wrapping_add(u64::from(c.inner()))
                .wrapping_add(u64::from(d))
                .wrapping_add(e as u64)
        });
        assert_eq!(acc, exp_acc);
        assert_eq!(scanner.next_token(), Some("END"));
    }

    #[test]
    fn test_bounded_int() {
        macro_rules! check {
            ($t:ty, $max:literal, $($token:literal),+ $(,)?) => {{
                type Bounded = BoundedInt<$t, $max>;
                let valid = ["0", stringify!($max), $($token),+];
                let padding = " ".repeat(64);
                let text = format!(
                    "{padding}{} {} END{padding}",
                    valid.join(" "),
                    ($max as $t) - 1,
                );
                let mut fast = unsafe { FastInput::from_slice(text.as_bytes()) };
                let mut scalar = Scanner::new(&text);
                fast.skip_whitespace();
                for _ in 0..=valid.len() {
                    assert_eq!(Bounded::scan(&mut fast), scalar.next_token().unwrap().parse::<$t>().ok());
                }
                assert_eq!(fast.next_token(), Some("END"));
            }};
        }
        check!(u8, 53, "7");
        check!(i8, 53, "-53", "-52");
        check!(u16, 10000, "1000");
        check!(i16, 10000, "-10000", "-9999");
        check!(u32, 250000, "123456");
        check!(i32, 250000, "-250000", "-249999");
        check!(i32, 99999999, "12345678", "-98765432", "-12345");
        check!(usize, 9, "7");
        check!(isize, 9, "-9", "-1");
        check!(usize, 1000000000, "100000000");
        check!(isize, 1000000000, "-1000000000", "-999999999");
        check!(u64, 10000000000, "1000000000");
        check!(i64, 10000000000, "-10000000000", "-9999999999");
        check!(u128, 100000000000000000000, "10000000000000000000");
        check!(
            i128,
            100000000000000000000,
            "-100000000000000000000",
            "-99999999999999999999"
        );

        type Index = BoundedInt<Usize1, 100_000>;
        assert_eq!(
            [1, 100_000, 99_999].map(Index::from_decimal),
            [0, 99_999, 99_998]
        );
        let text = "1 100000 99999 ".repeat(256) + "END                 ";
        let expected = [0, 99_999, 99_998].repeat(256);
        let mut scalar = unsafe { FastInput::from_slice(text.as_bytes()) };
        let mut bulk = unsafe { FastInput::from_slice(text.as_bytes()) };
        let values: Vec<_> = (0..expected.len())
            .map(|_| scalar.scan::<Index>())
            .collect();
        assert_eq!(values, expected);
        assert_eq!(
            bulk.scan_vec::<Index>(expected.len(), expected.len()),
            values
        );
        assert_eq!(scalar.next_token(), Some("END"));
        assert_eq!(bulk.next_token(), Some("END"));

        let text = format!("{}-9 12345678 END{}", " ".repeat(64), " ".repeat(64));
        let mut fast = unsafe { FastInput::from_slice(text.as_bytes()) };
        fast.skip_whitespace();
        assert_eq!(unsafe { fast.read_bounded_int::<true, 1>() } as i64, -9);
        assert_eq!(unsafe { fast.read_bounded_int::<false, 1>() }, 12345678);
        assert_eq!(fast.next_token(), Some("END"));
    }
}
