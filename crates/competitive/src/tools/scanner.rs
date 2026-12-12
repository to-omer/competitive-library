use std::{
    iter::{FromIterator, from_fn, repeat_with},
    marker::PhantomData,
};

pub fn read_stdin_all() -> String {
    use std::io::Read as _;
    let mut s = String::new();
    std::io::stdin().read_to_string(&mut s).expect("io error");
    s
}
pub fn read_stdin_all_unchecked() -> String {
    use std::io::Read as _;
    let mut buf = Vec::new();
    std::io::stdin().read_to_end(&mut buf).expect("io error");
    unsafe { String::from_utf8_unchecked(buf) }
}
pub fn read_all(mut reader: impl std::io::Read) -> String {
    let mut s = String::new();
    reader.read_to_string(&mut s).expect("io error");
    s
}
pub fn read_all_unchecked(mut reader: impl std::io::Read) -> String {
    let mut buf = Vec::new();
    reader.read_to_end(&mut buf).expect("io error");
    unsafe { String::from_utf8_unchecked(buf) }
}
pub fn read_stdin_line() -> String {
    let mut s = String::new();
    std::io::stdin().read_line(&mut s).expect("io error");
    s
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DecimalField {
    U32,
    I32,
    U64,
    I64,
}

impl DecimalField {
    /// Returns a field that decodes values of every kind, or `None` if any kind has no field.
    pub const fn common(kinds: &[Option<Self>]) -> Option<Self> {
        let (mut i, mut wide, mut signed, mut unsigned) = (0, false, false, false);
        while i < kinds.len() {
            match kinds[i] {
                Some(Self::U32) => unsigned = true,
                Some(Self::I32) => signed = true,
                Some(Self::U64) => (wide, unsigned) = (true, true),
                Some(Self::I64) => (wide, signed) = (true, true),
                None => return None,
            }
            i += 1;
        }
        Some(match (wide, signed, unsigned) {
            (false, false, true) => Self::U32,
            (false, true, false) => Self::I32,
            (_, false, true) => Self::U64,
            _ => Self::I64,
        })
    }
}

/// Wire layout used to decode a sequence of `T` without calling its scalar scanner.
pub struct ScanLayout<T> {
    field: Option<DecimalField>,
    u32_token_bounds: Option<(usize, usize)>,
    marker: PhantomData<fn(T) -> T>,
}

impl<T> ScanLayout<T> {
    /// # Safety
    /// Reading the declared field and calling `T::from_decimal` must consume the
    /// same input and yield the same result as `T::scan`. Token bounds must be
    /// `None`, or `Some((min, max))` with `min <= max`, every scan reading at
    /// most `max` tokens exclusively through `read_u8`, `read_u16`, or `read_u32`,
    /// and successful scans consuming at least `min`.
    pub const unsafe fn new(
        field: Option<DecimalField>,
        u32_token_bounds: Option<(usize, usize)>,
    ) -> Self {
        Self {
            field,
            u32_token_bounds,
            marker: PhantomData,
        }
    }

    pub const fn field(&self) -> Option<DecimalField> {
        self.field
    }

    pub const fn u32_token_bounds(&self) -> Option<(usize, usize)> {
        self.u32_token_bounds
    }
}

pub trait Scan: Sized {
    type Output;
    const LAYOUT: ScanLayout<Self> = ScanLayout {
        field: None,
        u32_token_bounds: None,
        marker: PhantomData,
    };
    /// Common decimal representation used to decode a fixed row.
    const ROW_FIELD: Option<DecimalField> = Self::LAYOUT.field;
    /// Converts a single declared decimal field. Signed fields are sign-extended.
    fn from_decimal(_bits: u64) -> Self::Output {
        unreachable!("this type has no decimal representation")
    }
    fn scan<S: ScanSource>(source: &mut S) -> Option<Self::Output>;
    fn scan_vec<S: ScanSource>(source: &mut S, size: usize, capacity: usize) -> Vec<Self::Output> {
        if let Some(kind) = Self::LAYOUT.field
            && let Some(values) =
                source.try_read_decimal_rows(size, capacity, kind, |[v]| Self::from_decimal(v))
        {
            return values;
        }
        source.read_records::<Self>(size, capacity)
    }
}
pub trait MarkedScan: Sized {
    type Output;
    fn mscan<S: ScanSource>(self, source: &mut S) -> Option<Self::Output>;
}

macro_rules! impl_token_integer {
    ($($method:ident: $ty:ty),* $(,)?) => {$(
        #[inline]
        fn $method(&mut self) -> Option<$ty> {
            self.next_token()?.parse().ok()
        }
    )*};
}

pub trait ScanSource: Sized {
    /// Reads a token under the source's input requirements.
    /// Checked sources return `None` at EOF; unchecked sources require available input.
    fn next_token(&mut self) -> Option<&str>;
    /// Skips separators without consuming the next token.
    #[inline]
    fn skip_whitespace(&mut self) {}
    impl_token_integer!(
        read_u8: u8, read_u16: u16, read_u32: u32, read_u64: u64, read_u128: u128, read_usize: usize,
        read_i8: i8, read_i16: i16, read_i32: i32, read_i64: i64, read_i128: i128, read_isize: isize,
    );
    #[inline]
    fn read_bounded<const SIGNED: bool, const DIGITS: u8>(&mut self) -> Option<u64> {
        match (SIGNED, DIGITS <= 8) {
            (false, true) => self.read_u32().map(u64::from),
            (false, false) => self.read_u64(),
            (true, true) => self.read_i32().map(|v| v as i64 as u64),
            (true, false) => self.read_i64().map(|v| v as u64),
        }
    }
    /// Panics if reading fails.
    #[inline]
    fn scan<T: Scan>(&mut self) -> T::Output {
        T::scan(self).expect("scan error")
    }
    /// Panics if reading fails.
    #[inline]
    fn mscan<T: MarkedScan>(&mut self, marker: T) -> T::Output {
        marker.mscan(self).expect("scan error")
    }
    fn scan_vec<T: Scan>(&mut self, size: usize, capacity: usize) -> Vec<T::Output> {
        if size == 0 {
            self.skip_whitespace();
        }
        T::scan_vec(self, size, capacity)
    }
    /// Whether to use a bulk decoder for `size` rows of `width` fields of type `T`.
    fn prefers_bulk_scan<T: Scan>(&self, _size: usize, _width: usize) -> bool {
        false
    }
    fn scan_array_vec<T: Scan, const N: usize>(
        &mut self,
        size: usize,
        capacity: usize,
    ) -> Vec<[T::Output; N]> {
        if size == 0 || N == 0 {
            self.skip_whitespace();
        }
        if let Some(kind) = T::LAYOUT.field
            && let Some(rows) =
                self.try_read_decimal_rows(size, capacity, kind, |bits: [u64; N]| {
                    bits.map(T::from_decimal)
                })
        {
            return rows;
        }
        let mut rows = Vec::with_capacity(size.max(capacity));
        rows.extend((0..size).map(|_| std::array::from_fn(|_| self.scan::<T>())));
        rows
    }
    /// Returns `None` without consuming input or calling `decode` when no bulk decoder is used.
    fn try_read_decimal_rows<T, const N: usize>(
        &mut self,
        _size: usize,
        _capacity: usize,
        _kind: DecimalField,
        _decode: impl FnMut([u64; N]) -> T,
    ) -> Option<Vec<T>> {
        None
    }
    fn read_records<T: Scan>(&mut self, size: usize, capacity: usize) -> Vec<T::Output> {
        scan_values::<T, _>(self, size, capacity)
    }
    #[inline]
    fn iter<T: Scan>(&mut self) -> ScannerIter<'_, Self, T> {
        ScannerIter {
            inner: self,
            _marker: PhantomData,
        }
    }
    /// Reads a counted sequence in bounded batches. Consume it fully before
    /// reading another field, since a batch may extend past the last yielded item.
    fn batched_iter<T: Scan>(&mut self, size: usize) -> impl ExactSizeIterator<Item = T::Output> {
        if size == 0 {
            self.skip_whitespace();
        }
        (0..size).map(|_| self.scan::<T>())
    }
}

#[derive(Clone, Debug)]
pub struct Scanner<'a, I: Iterator<Item = &'a str> = std::str::SplitAsciiWhitespace<'a>> {
    iter: I,
}
impl<'a> Scanner<'a> {
    pub fn new(s: &'a str) -> Self {
        Self {
            iter: s.split_ascii_whitespace(),
        }
    }
}
impl<'a, I: Iterator<Item = &'a str>> Scanner<'a, I> {
    pub fn new_from_iter(iter: I) -> Self {
        Self { iter }
    }
}
impl<'a, I: Iterator<Item = &'a str>> ScanSource for Scanner<'a, I> {
    fn next_token(&mut self) -> Option<&str> {
        self.iter.next()
    }
}

macro_rules! impl_scan {
    ($($t:ty)*) => {$(
        impl Scan for $t {
            type Output = Self;
            fn scan<I: ScanSource>(iter: &mut I) -> Option<Self> {
                iter.next_token()?.parse::<$t>().ok()
            }
        })*
    };
}
impl_scan!(char f32 f64 String);

macro_rules! impl_integer_scan {
    (@u32_token_bounds) => { None };
    (@u32_token_bounds $n:literal) => { Some(($n, $n)) };
    (@kind) => { None };
    (@kind $kind:expr) => { Some($kind) };
    (@convert) => {};
    (@convert $kind:expr) => {
        #[inline]
        fn from_decimal(bits: u64) -> Self { bits as Self }
    };
    ($($t:ty => $read:ident $(/ $kind:expr)? $(; $width:literal)?),* $(,)?) => {$(
        impl Scan for $t {
            type Output = Self;
            const LAYOUT: ScanLayout<Self> = {
                // Scan delegates to the primitive reader of this width.
                unsafe { ScanLayout::new(impl_integer_scan!(@kind $($kind)?), impl_integer_scan!(@u32_token_bounds $($width)?)) }
            };
            impl_integer_scan!(@convert $($kind)?);
            #[inline]
            fn scan<S: ScanSource>(source: &mut S) -> Option<Self> {
                source.$read()
            }
        }
    )*};
}
impl_integer_scan!(
    u8 => read_u8 / DecimalField::U32; 1, u16 => read_u16 / DecimalField::U32; 1, u32 => read_u32 / DecimalField::U32; 1,
    u64 => read_u64 / DecimalField::U64, u128 => read_u128,
    usize => read_usize / if usize::BITS == 64 { DecimalField::U64 } else { DecimalField::U32 },
    i8 => read_i8 / DecimalField::I32, i16 => read_i16 / DecimalField::I32, i32 => read_i32 / DecimalField::I32,
    i64 => read_i64 / DecimalField::I64, i128 => read_i128,
    isize => read_isize / if isize::BITS == 64 { DecimalField::I64 } else { DecimalField::I32 },
);

fn scan_values<T, S>(source: &mut S, size: usize, capacity: usize) -> Vec<T::Output>
where
    T: Scan,
    S: ScanSource,
{
    let mut values = Vec::with_capacity(capacity.max(size));
    values.extend((0..size).map(|_| source.scan::<T>()));
    values
}

macro_rules! impl_scan_tuple {
    (@vec) => {};
    (@vec $($T:ident $field:ident)+) => {
        const ROW_FIELD: Option<DecimalField> = DecimalField::common(&[$($T::LAYOUT.field),+]);
        fn scan_vec<S: ScanSource>(source: &mut S, size: usize, capacity: usize) -> Vec<Self::Output> {
            if let Some(kind) = Self::ROW_FIELD
                && let Some(rows) = source.try_read_decimal_rows(size, capacity, kind, |[$($field),+]| ($($T::from_decimal($field),)+))
            {
                return rows;
            }
            source.read_records::<Self>(size, capacity)
        }
    };
    (@bounds) => { Some((0usize, 0usize)) };
    (@bounds $($T:ident)+) => {
        'bounds: {
            let bounds = (0usize, 0usize);
            $(
                let Some(field) = $T::LAYOUT.u32_token_bounds else { break 'bounds None };
                let bounds = (bounds.0 + field.0, bounds.1 + field.1);
            )+
            Some(bounds)
        }
    };
    (@impl $($T:ident $field:ident)*) => {
        impl<$($T: Scan),*> Scan for ($($T,)*) {
            type Output = ($(<$T as Scan>::Output,)*);
            const LAYOUT: ScanLayout<Self> = ScanLayout {
                field: None,
                u32_token_bounds: impl_scan_tuple!(@bounds $($T)*),
                marker: PhantomData,
            };
            impl_scan_tuple!(@vec $($T $field)*);
            #[inline]
            fn scan<It: ScanSource>(_iter: &mut It) -> Option<Self::Output> {
                Some(($(<$T as Scan>::scan(_iter)?,)*))
            }
        }
    };
    (@inner [$($args:tt)*] $U:ident $u:ident $($rest:tt)*) => {
        impl_scan_tuple!(@impl $($args)*);
        impl_scan_tuple!(@inner [$($args)* $U $u] $($rest)*);
    };
    (@inner [$($args:tt)*]) => { impl_scan_tuple!(@impl $($args)*); };
}
impl_scan_tuple!(@inner [] A a B b C c D d E e F f G g H h I i J j K k);

pub struct ScannerIter<'a, S, T> {
    inner: &'a mut S,
    _marker: PhantomData<fn() -> T>,
}
impl<S: ScanSource, T: Scan> Iterator for ScannerIter<'_, S, T> {
    type Item = T::Output;
    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        T::scan(self.inner)
    }
}

/// scan a value with Scanner
///
/// - `scan_value!(scanner, ELEMENT)`
///
/// ELEMENT :=
/// - `$ty`: Scan
/// - `&str`: borrowed token; the source stays borrowed until its last use
/// - `@$expr`: MarkedScan
/// - `$ty = $expr`: MarkedScan
/// - `[ELEMENT; $expr]`: vector
/// - `[$ty; $len; capacity $capacity]`: vector with reserved capacity
/// - `[ELEMENT; const $expr]`: array
/// - `[ELEMENT]`: iterator
/// - `[ELEMENT; iter $expr]`: iterator of the specified length
/// - `($(ELEMENT)*,)`: tuple
#[macro_export]
macro_rules! scan_value {
    (@vector $scanner:ident, [$($spec:tt)*] $len:expr, $ty:ty, $width:expr, |$size:ident| $bulk:expr) => {{
        let $size = $len;
        if $scanner.prefers_bulk_scan::<$ty>($size, $width) {
            $bulk
        } else {
            $crate::scan_value!(@repeat $scanner, [$($spec)*] $size)
        }
    }};
    (@repeat $scanner:tt, [$($t:tt)*] $len:expr)                             => { { $crate::scan_value!(@iter $scanner, [$($t)*] $len).collect::<Vec<_>>() } };
    (@repeat $scanner:tt, [$($t:tt)*])                                       => { { ::std::iter::repeat_with(|| $crate::scan_value!(@inner $scanner, [] $($t)*)) } };
    (@iter $scanner:tt, [$($t:tt)*] $len:expr)                               => {{ let size = $len; if size == 0 { $scanner.skip_whitespace(); } $crate::scan_value!(@repeat $scanner, [$($t)*]).take(size) }};
    (@array $scanner:tt, [$($t:tt)*] $len:expr)                              => { { if $len == 0 { $scanner.skip_whitespace(); } $crate::array![|| $crate::scan_value!(@inner $scanner, [] $($t)*); $len] } };
    (@tuple $scanner:tt, [$([$($args:tt)*])*])                               => { ($($($args)*,)*) };
    (@sparen $scanner:tt, [] @$e:expr; $($t:tt)*)                            => { $crate::scan_value!(@sparen $scanner, [@$e] $($t)*) };
    (@sparen $scanner:tt, [] ($($tt:tt)*); $($t:tt)*)                        => { $crate::scan_value!(@sparen $scanner, [($($tt)*)] $($t)*) };
    (@sparen $scanner:tt, [] [$($tt:tt)*]; $($t:tt)*)                        => { $crate::scan_value!(@sparen $scanner, [[$($tt)*]] $($t)*) };
    (@sparen $scanner:tt, [] $ty:ty = $e:expr; $($t:tt)*)                    => { $crate::scan_value!(@sparen $scanner, [$ty = $e] $($t)*) };
    (@sparen $scanner:tt, [] $ty:path; $($t:tt)*)                             => { $crate::scan_value!(@sparen $scanner, [$ty] $($t)*) };
    (@sparen $scanner:tt, [] $ty:ty; $($t:tt)*)                              => { $crate::scan_value!(@sparen $scanner, [$ty] $($t)*) };
    (@sparen $scanner:tt, [] $($args:tt)*)                                   => { $crate::scan_value!(@repeat $scanner, [$($args)*]) };
    (@sparen $scanner:tt, [$($args:tt)+] const $len:expr)                    => { $crate::scan_value!(@array $scanner, [$($args)+] $len) };
    (@sparen $scanner:ident, [($a:path, $b:path, $c:path, $d:path, $e:path, $f:path, $g:path, $h:path, $i:path, $j:path, $k:path, $l:path $(, $rest:path)* $(,)?)] iter $len:expr) => {
        $crate::scan_value!(@iter $scanner, [($a, $b, $c, $d, $e, $f, $g, $h, $i, $j, $k, $l $(, $rest)*)] $len)
    };
    (@sparen $scanner:ident, [($($field:path),+ $(,)?)] iter $len:expr)       => { $scanner.batched_iter::<($($field,)+)>($len) };
    (@sparen $scanner:ident, [$ty:path] iter $len:expr)                       => { $scanner.batched_iter::<$ty>($len) };
    (@sparen $scanner:tt, [$($args:tt)+] iter $len:expr)                     => { $crate::scan_value!(@iter $scanner, [$($args)+] $len) };
    (@sparen $scanner:ident, [[$ty:path; const $width:expr]] $len:expr; capacity $capacity:expr) => {{ let size = $len; let capacity = $capacity; $scanner.scan_array_vec::<$ty, { $width }>(size, capacity) }};
    (@sparen $scanner:ident, [[$ty:path; const $width:expr]] $len:expr) => {
        $crate::scan_value!(@vector $scanner, [[$ty; const $width]] $len, $ty, $width, |size| $scanner.scan_array_vec::<$ty, { $width }>(size, size))
    };
    (@sparen $scanner:tt, [$($args:tt)+] $len:expr; capacity $capacity:expr) => {{ let size = $len; let capacity = $capacity; $scanner.scan_vec::<$($args)+>(size, capacity) }};
    (@sparen $scanner:ident, [($a:path, $b:path, $c:path, $d:path, $e:path, $f:path, $g:path, $h:path, $i:path, $j:path, $k:path, $l:path $(, $rest:path)* $(,)?)] $len:expr) => {
        $crate::scan_value!(@repeat $scanner, [($a, $b, $c, $d, $e, $f, $g, $h, $i, $j, $k, $l $(, $rest)*)] $len)
    };
    (@sparen $scanner:ident, [($($field:path),+ $(,)?)] $len:expr) => {
        $crate::scan_value!(@vector $scanner, [($($field,)+)] $len, ($($field,)+), 1, |size| $scanner.scan_vec::<($($field,)+)>(size, size))
    };
    (@sparen $scanner:ident, [$ty:path] $len:expr) => {
        $crate::scan_value!(@vector $scanner, [$ty] $len, $ty, 1, |size| $scanner.scan_vec::<$ty>(size, size))
    };
    (@sparen $scanner:tt, [$($args:tt)+] $len:expr)                          => { $crate::scan_value!(@repeat $scanner, [$($args)+] $len) };
    (@$tag:ident $scanner:tt, [[$($args:tt)*]])                              => { $($args)* };
    (@$tag:ident $scanner:tt, [$($args:tt)*] @$e:expr $(, $($t:tt)*)?)       => { $crate::scan_value!(@$tag $scanner, [$($args)* [$scanner.mscan($e)]] $(, $($t)*)?) };
    (@$tag:ident $scanner:tt, [$($args:tt)*] ($($tuple:tt)*) $($t:tt)*)      => { $crate::scan_value!(@$tag $scanner, [$($args)* [$crate::scan_value!(@tuple $scanner, [] $($tuple)*)]] $($t)*) };
    (@$tag:ident $scanner:tt, [$($args:tt)*] [$($tt:tt)*] $($t:tt)*)         => { $crate::scan_value!(@$tag $scanner, [$($args)* [$crate::scan_value!(@sparen $scanner, [] $($tt)*)]] $($t)*) };
    (@$tag:ident $scanner:tt, [$($args:tt)*] &str $(, $($t:tt)*)?)           => { $crate::scan_value!(@$tag $scanner, [$($args)* [$scanner.next_token().expect("scan error")]] $(, $($t)*)?) };
    (@$tag:ident $scanner:tt, [$($args:tt)*] $ty:ty = $e:expr $(, $($t:tt)*)?) => { $crate::scan_value!(@$tag $scanner, [$($args)* [{ let _tmp: $ty = $scanner.mscan($e); _tmp }]] $(, $($t)*)?) };
    (@$tag:ident $scanner:tt, [$($args:tt)*] $ty:ty $(, $($t:tt)*)?)         => { $crate::scan_value!(@$tag $scanner, [$($args)* [$scanner.scan::<$ty>()]] $(, $($t)*)?) };
    (@$tag:ident $scanner:tt, [$($args:tt)*] , $($t:tt)*)                    => { $crate::scan_value!(@$tag $scanner, [$($args)*] $($t)*) };
    (@$tag:ident $scanner:tt, [$($args:tt)*])                                => { ::std::compile_error!(::std::stringify!($($args)*)) };
    (src = $src:expr, $($t:tt)*)                                               => { { let mut __scanner = Scanner::new($src); $crate::scan_value!(@inner __scanner, [] $($t)*) } };
    (iter = $iter:expr, $($t:tt)*)                                             => { { let mut __scanner = Scanner::new_from_iter($iter); $crate::scan_value!(@inner __scanner, [] $($t)*) } };
    ($scanner:ident, $($t:tt)*)                                                 => { $crate::scan_value!(@inner $scanner, [] $($t)*) };
    ($scanner:expr, $($t:tt)*) => { $crate::scan_value!(@inner ($scanner), [] $($t)*) }
}

/// scan and bind values with Scanner
///
/// - `scan!(scanner, $($pat $(: ELEMENT)?),*)`
#[macro_export]
macro_rules! scan {
    (@assert $p:pat) => {};
    (@assert $($p:tt)*) => { ::std::compile_error!(::std::concat!("expected pattern, found `", ::std::stringify!($($p)*), "`")); };
    (@pat $scanner:tt, [] [])                                                     => {};
    (@pat $scanner:tt, [] [] , $($t:tt)*)                                         => { $crate::scan!(@pat $scanner, [] [] $($t)*) };
    (@pat $scanner:tt, [$($p:tt)*] [] $x:ident $($t:tt)*)                         => { $crate::scan!(@pat $scanner, [$($p)* $x] [] $($t)*) };
    (@pat $scanner:tt, [$($p:tt)*] [] :: $($t:tt)*)                               => { $crate::scan!(@pat $scanner, [$($p)* ::] [] $($t)*) };
    (@pat $scanner:tt, [$($p:tt)*] [] & $($t:tt)*)                                => { $crate::scan!(@pat $scanner, [$($p)* &] [] $($t)*) };
    (@pat $scanner:tt, [$($p:tt)*] [] ($($x:tt)*) $($t:tt)*)                      => { $crate::scan!(@pat $scanner, [$($p)* ($($x)*)] [] $($t)*) };
    (@pat $scanner:tt, [$($p:tt)*] [] [$($x:tt)*] $($t:tt)*)                      => { $crate::scan!(@pat $scanner, [$($p)* [$($x)*]] [] $($t)*) };
    (@pat $scanner:tt, [$($p:tt)*] [] {$($x:tt)*} $($t:tt)*)                      => { $crate::scan!(@pat $scanner, [$($p)* {$($x)*}] [] $($t)*) };
    (@pat $scanner:tt, [$($p:tt)*] [] : $($t:tt)*)                                => { $crate::scan!(@ty  $scanner, [$($p)*] [] $($t)*) };
    (@pat $scanner:tt, [$($p:tt)*] [] $($t:tt)*)                                  => { $crate::scan!(@let $scanner, [$($p)*] [usize] $($t)*) };
    (@ty  $scanner:tt, [$($p:tt)*] [$($tt:tt)*] @$e:expr $(, $($t:tt)*)?)         => { $crate::scan!(@let $scanner, [$($p)*] [$($tt)* @$e] $(, $($t)*)?) };
    (@ty  $scanner:tt, [$($p:tt)*] [$($tt:tt)*] ($($x:tt)*) $($t:tt)*)            => { $crate::scan!(@let $scanner, [$($p)*] [$($tt)* ($($x)*)] $($t)*) };
    (@ty  $scanner:tt, [$($p:tt)*] [$($tt:tt)*] [$($x:tt)*] $($t:tt)*)            => { $crate::scan!(@let $scanner, [$($p)*] [$($tt)* [$($x)*]] $($t)*) };
    (@ty  $scanner:tt, [$($p:tt)*] [$($tt:tt)*] &str $(, $($t:tt)*)?)             => { $crate::scan!(@let $scanner, [$($p)*] [$($tt)* &str] $(, $($t)*)?) };
    (@ty  $scanner:tt, [$($p:tt)*] [$($tt:tt)*] $ty:ty = $e:expr $(, $($t:tt)*)?) => { $crate::scan!(@let $scanner, [$($p)*] [$($tt)* $ty = $e] $(, $($t)*)?) };
    (@ty  $scanner:tt, [$($p:tt)*] [$($tt:tt)*] $ty:ty $(, $($t:tt)*)?)           => { $crate::scan!(@let $scanner, [$($p)*] [$($tt)* $ty] $(, $($t)*)?) };
    (@let $scanner:tt, [$($p:tt)*] [$($tt:tt)*] $($t:tt)*) => {
        $crate::scan!{@assert $($p)*}
        let $($p)* = $crate::scan_value!($scanner, $($tt)*);
        $crate::scan!(@pat $scanner, [] [] $($t)*)
    };
    (src = $src:expr, $($t:tt)*)   => { let mut __scanner = Scanner::new($src); $crate::scan!(@pat __scanner, [] [] $($t)*) };
    (iter = $iter:expr, $($t:tt)*) => { let mut __scanner = Scanner::new_from_iter($iter); $crate::scan!(@pat __scanner, [] [] $($t)*) };
    ($scanner:ident, $($t:tt)*) => { $crate::scan!(@pat $scanner, [] [] $($t)*) };
    ($scanner:expr, $($t:tt)*) => { $crate::scan!(@pat ($scanner), [] [] $($t)*) }
}

/// define enum scan rules
///
/// # Example
/// ```rust
/// # use competitive::{define_enum_scan, tools::{CharsWithBase, Scan, ScanSource, Scanner, Usize1}};
/// define_enum_scan! {
///   enum Query: u8 {
///     0 => Noop,
///     1 => Args { i: Usize1, s: char },
///     9 => Complex { n: usize, c: [(usize, Vec<usize> = CharsWithBase('a')); n] },
///   }
/// }
/// ```
#[macro_export]
macro_rules! define_enum_scan {
    (@field_ty @repeat [$($t:tt)*] $($len:expr)?)                           => { Vec<$crate::define_enum_scan!(@field_ty $($t)*)> };
    (@field_ty @array [$($t:tt)*] $len:expr)                                => { [$crate::define_enum_scan!(@field_ty $($t)*); $len] };
    (@field_ty @tuple [$([$($args:tt)*])*])                                 => { ($( $($args)* ,)*) };
    (@field_ty @sparen [] ($($tt:tt)*); $($t:tt)*)                          => { $crate::define_enum_scan!(@field_ty @sparen [($($tt)*)] $($t)*) };
    (@field_ty @sparen [] [$($tt:tt)*]; $($t:tt)*)                          => { $crate::define_enum_scan!(@field_ty @sparen [[$($tt)*]] $($t)*) };
    (@field_ty @sparen [] $ty:ty = $e:expr; $($t:tt)*)                      => { $crate::define_enum_scan!(@field_ty @sparen [$ty = $e] $($t)*) };
    (@field_ty @sparen [] $ty:ty; $($t:tt)*)                                => { $crate::define_enum_scan!(@field_ty @sparen [$ty] $($t)*) };
    (@field_ty @sparen [] $($args:tt)*)                                     => { $crate::define_enum_scan!(@field_ty @repeat [$($args)*]) };
    (@field_ty @sparen [$($args:tt)+] const $len:expr)                      => { $crate::define_enum_scan!(@field_ty @array [$($args)+] $len) };
    (@field_ty @sparen [$($args:tt)+] $len:expr)                            => { $crate::define_enum_scan!(@field_ty @repeat [$($args)+] $len) };
    (@field_ty @$tag:ident [$($args:tt)*] ($($tuple:tt)*) $($t:tt)*)        => { $crate::define_enum_scan!(@field_ty @$tag [$($args)* [$crate::define_enum_scan!(@field_ty @tuple [] $($tuple)*)]] $($t)*) };
    (@field_ty @$tag:ident [$($args:tt)*] [$($tt:tt)*] $($t:tt)*)           => { $crate::define_enum_scan!(@field_ty @$tag [$($args)* [$crate::define_enum_scan!(@field_ty @sparen [] $($tt)*)]] $($t)*) };
    (@field_ty @$tag:ident [$($args:tt)*] $ty:ty = $e:expr $(, $($t:tt)*)?) => { $crate::define_enum_scan!(@field_ty @$tag [$($args)* [$ty]] $(, $($t)*)?) };
    (@field_ty @$tag:ident [$($args:tt)*] $ty:ty $(, $($t:tt)*)?)           => { $crate::define_enum_scan!(@field_ty @$tag [$($args)* [<$ty as Scan>::Output]] $(, $($t)*)?) };
    (@field_ty @$tag:ident [$($args:tt)*] , $($t:tt)*)                      => { $crate::define_enum_scan!(@field_ty @$tag [$($args)*] $($t)*) };
    (@field_ty @$tag:ident [[$($args:tt)*]])                                => { $($args)* };
    (@field_ty @$tag:ident [$($args:tt)*])                                  => { ::std::compile_error!(::std::stringify!($($args)*)) };
    (@field_ty $($t:tt)*) => { $crate::define_enum_scan!(@field_ty @inner [] $($t)*) };

    (@u32_token_bounds raw) => { ::std::option::Option::<(usize, usize)>::None };
    (@u32_token_bounds [$($t:tt)*]) => { ::std::option::Option::<(usize, usize)>::None };
    (@u32_token_bounds ()) => { ::std::option::Option::Some((0usize, 0usize)) };
    (@u32_token_bounds ($($ty:path),+ $(,)?)) => {{
        let mut range = (0usize, 0usize);
        let mut ok = true;
        $(
            if let ::std::option::Option::Some(b) = <$ty as Scan>::LAYOUT.u32_token_bounds() {
                range = (range.0 + b.0, range.1 + b.1);
            } else {
                ok = false;
            }
        )+
        if ok { ::std::option::Option::Some(range) } else { ::std::option::Option::None }
    }};
    (@u32_token_bounds ($($t:tt)*)) => { ::std::option::Option::<(usize, usize)>::None };
    (@u32_token_bounds $ty:ty = $e:expr) => { ::std::option::Option::<(usize, usize)>::None };
    (@u32_token_bounds $ty:ty) => { <$ty as Scan>::LAYOUT.u32_token_bounds() };
    (@tag_expr raw, $iter:ident) => { ScanSource::next_token($iter)? };
    (@tag_expr $d:ty, $iter:ident) => { <$d as Scan>::scan($iter)? };
    (@variant ([$($attr:tt)*] $vis:vis $T:ident $d:tt) [$($vars:tt)*]) => { $crate::define_enum_scan! { @def $($attr)* $vis enum $T : $d { $($vars)* } } };
    (@variant $ctx:tt [$($vars:tt)*] $p:pat => $v:ident { $($fs:tt)* } $($rest:tt)*) => { $crate::define_enum_scan! { @field   $ctx [$($vars)*] $p => $v [] $($fs)* ; $($rest)* } };
    (@variant $ctx:tt [$($vars:tt)*] $p:pat => $v:ident $($rest:tt)*)                    => { $crate::define_enum_scan! { @variant $ctx [$($vars)* $p => $v ,] $($rest)* } };
    (@variant $ctx:tt [$($vars:tt)*] , $($rest:tt)*)                                     => { $crate::define_enum_scan! { @variant $ctx [$($vars)*] $($rest)* } };
    (@endfield $ctx:tt [$($vars:tt)*] $p:pat => $v:ident [$($fs:tt)*] [$f:ident : $($spec:tt)*] , $($rest:tt)*) => { $crate::define_enum_scan! { @field $ctx [$($vars)*] $p => $v [$($fs)* [$f : $($spec)*]] $($rest)* } };
    (@endfield $ctx:tt [$($vars:tt)*] $p:pat => $v:ident [$($fs:tt)*] [$f:ident : $($spec:tt)*] ; $($rest:tt)*) => { $crate::define_enum_scan! { @variant $ctx [$($vars)* $p => $v { $($fs)* [$f : $($spec)*] } ,] $($rest)* } };
    (@field $ctx:tt [$($vars:tt)*] $p:pat => $v:ident [$($fs:tt)*] ; $($rest:tt)*)                                  => { $crate::define_enum_scan! { @variant $ctx [$($vars)* $p => $v { $($fs)* } ,] $($rest)* } };
    (@field $ctx:tt [$($vars:tt)*] $p:pat => $v:ident [$($fs:tt)*] $f:ident : ($($tuple:tt)*) $sep:tt $($rest:tt)*) => { $crate::define_enum_scan! { @endfield $ctx [$($vars)*] $p => $v [$($fs)*] [$f : ($($tuple)*)] $sep $($rest)* } };
    (@field $ctx:tt [$($vars:tt)*] $p:pat => $v:ident [$($fs:tt)*] $f:ident : [$($x:tt)*] $sep:tt $($rest:tt)*)     => { $crate::define_enum_scan! { @endfield $ctx [$($vars)*] $p => $v [$($fs)*] [$f : [$($x)*]] $sep $($rest)* } };
    (@field $ctx:tt [$($vars:tt)*] $p:pat => $v:ident [$($fs:tt)*] $f:ident : $ty:ty = $e:expr , $($rest:tt)*)      => { $crate::define_enum_scan! { @endfield $ctx [$($vars)*] $p => $v [$($fs)*] [$f : $ty = $e] , $($rest)* } };
    (@field $ctx:tt [$($vars:tt)*] $p:pat => $v:ident [$($fs:tt)*] $f:ident : $ty:ty ; $($rest:tt)*)                => { $crate::define_enum_scan! { @endfield $ctx [$($vars)*] $p => $v [$($fs)*] [$f : $ty] ; $($rest)* } };
    (@field $ctx:tt [$($vars:tt)*] $p:pat => $v:ident [$($fs:tt)*] $f:ident : $ty:ty = $e:expr ; $($rest:tt)*)      => { $crate::define_enum_scan! { @endfield $ctx [$($vars)*] $p => $v [$($fs)*] [$f : $ty = $e] ; $($rest)* } };
    (@field $ctx:tt [$($vars:tt)*] $p:pat => $v:ident [$($fs:tt)*] $f:ident : $ty:ty , $($rest:tt)*)                => { $crate::define_enum_scan! { @endfield $ctx [$($vars)*] $p => $v [$($fs)*] [$f : $ty] , $($rest)* } };
    (
        @def
        $(#[$attr:meta])*
        $vis:vis enum $T:ident : $d:tt {
            $( $p:pat => $v:ident $( { $( [$f:ident : $($spec:tt)*] )* } )?, )*
        }
    ) => {
        $(#[$attr])*
        $vis enum $T {
            $( $v $( { $( $f : $crate::define_enum_scan!(@field_ty $($spec)*) ),* } )? ),*
        }
        impl Scan for $T {
            type Output = Self;
            const LAYOUT: $crate::ScanLayout<Self> = {
                let u32_token_bounds = 'fields: {
                    let ::std::option::Option::Some(tag) = $crate::define_enum_scan!(@u32_token_bounds $d) else {
                        break 'fields ::std::option::Option::None;
                    };
                    let mut min = usize::MAX;
                    let mut max = 0;
                    $(
                        let range = tag;
                        $($(
                            let ::std::option::Option::Some(field) = $crate::define_enum_scan!(@u32_token_bounds $($spec)*) else {
                                break 'fields ::std::option::Option::None;
                            };
                            let range = (range.0 + field.0, range.1 + field.1);
                        )*)?
                        if range.0 < min { min = range.0; }
                        if range.1 > max { max = range.1; }
                    )*
                    if min <= max { ::std::option::Option::Some((min, max)) } else { ::std::option::Option::None }
                };
                // The bounds include the tag and every possible variant.
                unsafe { $crate::ScanLayout::new(None, u32_token_bounds) }
            };
            fn scan<I: ScanSource>(iter: &mut I) -> Option<Self> {
                let tag = $crate::define_enum_scan!(@tag_expr $d, iter);
                match tag {
                    $(
                        $p => {
                            $($(
                                let $f = $crate::scan_value!((*iter), $($spec)* );
                            )*)?
                            Some($T::$v $( { $( $f ),* } )?)
                        }
                    ),*
                    _ => None,
                }
            }
        }
    };
    (
        $(#[$attr:meta])*
        $vis:vis enum $T:ident : raw {
            $($body:tt)*
        }
    ) => {
        $crate::define_enum_scan! { @variant ([$(#[$attr])*] $vis $T raw) [] $($body)* }
    };
    (
        $(#[$attr:meta])*
        $vis:vis enum $T:ident : $d:ty {
            $($body:tt)*
        }
    ) => {
        $crate::define_enum_scan! { @variant ([$(#[$attr])*] $vis $T $d) [] $($body)* }
    };
}

/// Defines a scanned record. A field marked `#[when(condition)]` is read only
/// when the condition holds, and takes its default value otherwise.
#[macro_export]
macro_rules! define_struct_scan {
    (@min $width:expr) => { $width };
    (@min $width:expr, $condition:expr) => { 0usize };
    (@read $input:ident, $ty:ty) => { <$ty as Scan>::scan($input)? };
    (@read $input:ident, $ty:ty, $condition:expr) => {{
        // A return in the predicate must not skip the remaining required fields.
        #[allow(unused_mut)]
        let mut present = || $condition;
        if present() { <$ty as Scan>::scan($input)? } else { Default::default() }
    }};
    (
        $(#[$attr:meta])* $vis:vis struct $name:ident {
            $($(#[when($condition:expr)])? $field_vis:vis $field:ident: $ty:ty),* $(,)?
        }
    ) => {
        $(#[$attr])* $vis struct $name { $($field_vis $field: <$ty as Scan>::Output),* }
        impl Scan for $name {
            type Output = Self;
            const LAYOUT: $crate::ScanLayout<Self> = {
                let u32_token_bounds = 'bounds: {
                    let bounds = (0usize, 0usize);
                    $(
                        let ::std::option::Option::Some(field) = <$ty as Scan>::LAYOUT.u32_token_bounds() else {
                            break 'bounds ::std::option::Option::None;
                        };
                        let bounds = (bounds.0 + $crate::define_struct_scan!(@min field.0 $(, $condition)?), bounds.1 + field.1);
                    )*
                    ::std::option::Option::Some(bounds)
                };
                // Each field is scanned once or omitted according to its condition.
                unsafe { $crate::ScanLayout::new(None, u32_token_bounds) }
            };
            fn scan<S: ScanSource>(input: &mut S) -> Option<Self> {
                $(let $field = $crate::define_struct_scan!(@read input, $ty $(, $condition)?);)*
                Some(Self { $($field),* })
            }
        }
    };
}

#[derive(Debug, Copy, Clone)]
pub enum Usize1 {}
impl Scan for Usize1 {
    type Output = usize;
    fn scan<I: ScanSource>(iter: &mut I) -> Option<Self::Output> {
        <usize as Scan>::scan(iter)?.checked_sub(1)
    }
}

/// Scans values with `|x| <= MAX`. With `Usize1`, reads `1..=MAX` and subtracts one.
#[derive(Debug, Copy, Clone)]
pub struct BoundedInt<T, const MAX: u128>(PhantomData<fn() -> T>);

macro_rules! impl_bounded_int_scan {
    ($signed:literal, $r8:ident, $r16:ident, $r32:ident $m32:expr, $r64:ident $m64:expr, $r128:ident, $f32:ident $f64:ident, $cast:ty; $($t:ty)*) => {$(
        impl<const MAX: u128> Scan for BoundedInt<$t, MAX> {
            type Output = $t;
            const LAYOUT: ScanLayout<Self> = unsafe {
                if MAX <= $m32 as u128 || size_of::<$t>() <= 4 {
                    ScanLayout::new(Some(DecimalField::$f32), if $signed { None } else { Some((1, 1)) })
                } else if MAX <= $m64 as u128 || size_of::<$t>() <= 8 {
                    ScanLayout::new(Some(DecimalField::$f64), None)
                } else {
                    ScanLayout::new(None, None)
                }
            };
            #[inline]
            fn from_decimal(bits: u64) -> $t {
                bits as $cast as $t
            }
            #[inline]
            fn scan<S>(s: &mut S) -> Option<$t>
            where
                S: ScanSource,
            {
                match () {
                    _ if size_of::<$t>() == 1 => s.$r8().map(|v| v as $t),
                    _ if size_of::<$t>() == 2 => s.$r16().map(|v| v as $t),
                    _ if MAX < 10 => s.read_bounded::<$signed, 1>().map(|v| v as $cast as $t),
                    _ if MAX <= 99_999_999 => s.read_bounded::<$signed, 8>().map(|v| v as $cast as $t),
                    _ if MAX <= $m32 as u128 || size_of::<$t>() == 4 => s.$r32().map(|v| v as $t),
                    _ if MAX <= 9_999_999_999_999_999 => s.read_bounded::<$signed, 16>().map(|v| v as $cast as $t),
                    _ if MAX <= $m64 as u128 || size_of::<$t>() == 8 => s.$r64().map(|v| v as $t),
                    _ => s.$r128().map(|v| v as $t),
                }
            }
        }
    )*};
}
impl_bounded_int_scan!(false, read_u8, read_u16, read_u32 u32::MAX, read_u64 u64::MAX, read_u128, U32 U64, u64; u8 u16 u32 u64 u128 usize);
impl_bounded_int_scan!(true, read_i8, read_i16, read_i32 i32::MAX, read_i64 i64::MAX, read_i128, I32 I64, i64; i8 i16 i32 i64 i128 isize);

impl<const MAX: u128> Scan for BoundedInt<Usize1, MAX> {
    type Output = usize;
    const LAYOUT: ScanLayout<Self> = {
        let layout = BoundedInt::<usize, MAX>::LAYOUT;
        // The input layout is identical; both decoders subtract one for valid input.
        unsafe { ScanLayout::new(layout.field(), layout.u32_token_bounds()) }
    };
    #[inline]
    fn from_decimal(bits: u64) -> usize {
        BoundedInt::<usize, MAX>::from_decimal(bits).wrapping_sub(1)
    }
    #[inline]
    fn scan<S: ScanSource>(source: &mut S) -> Option<usize> {
        BoundedInt::<usize, MAX>::scan(source)?.checked_sub(1)
    }
}

#[derive(Debug, Copy, Clone)]
pub struct CharWithBase(pub char);
impl MarkedScan for CharWithBase {
    type Output = usize;
    fn mscan<I: ScanSource>(self, iter: &mut I) -> Option<Self::Output> {
        Some((<char as Scan>::scan(iter)? as u8 - self.0 as u8) as usize)
    }
}
#[derive(Debug, Copy, Clone)]
pub enum Chars {}
impl Scan for Chars {
    type Output = Vec<char>;
    fn scan<I: ScanSource>(iter: &mut I) -> Option<Self::Output> {
        let s = iter.next_token()?;
        if s.is_ascii() {
            Some(s.bytes().map(char::from).collect())
        } else {
            Some(s.chars().collect())
        }
    }
}
#[derive(Debug, Copy, Clone)]
pub struct CharsWithBase(pub char);
impl MarkedScan for CharsWithBase {
    type Output = Vec<usize>;
    fn mscan<I: ScanSource>(self, iter: &mut I) -> Option<Self::Output> {
        Some(
            iter.next_token()?
                .chars()
                .map(|c| (c as u8 - self.0 as u8) as usize)
                .collect(),
        )
    }
}
#[derive(Debug, Copy, Clone)]
pub enum Byte1 {}
impl Scan for Byte1 {
    type Output = u8;
    fn scan<I: ScanSource>(iter: &mut I) -> Option<Self::Output> {
        let bytes = iter.next_token()?.as_bytes();
        assert_eq!(bytes.len(), 1);
        Some(bytes[0])
    }
}
#[derive(Debug, Copy, Clone)]
pub struct ByteWithBase(pub u8);
impl MarkedScan for ByteWithBase {
    type Output = usize;
    fn mscan<I: ScanSource>(self, iter: &mut I) -> Option<Self::Output> {
        Some((<char as Scan>::scan(iter)? as u8 - self.0) as usize)
    }
}
#[derive(Debug, Copy, Clone)]
pub enum Bytes {}
impl Scan for Bytes {
    type Output = Vec<u8>;
    fn scan<I: ScanSource>(iter: &mut I) -> Option<Self::Output> {
        Some(iter.next_token()?.as_bytes().to_vec())
    }
}
#[derive(Debug, Copy, Clone)]
pub struct BytesWithBase(pub u8);
impl MarkedScan for BytesWithBase {
    type Output = Vec<usize>;
    fn mscan<I: ScanSource>(self, iter: &mut I) -> Option<Self::Output> {
        Some(
            iter.next_token()?
                .bytes()
                .map(|c| (c - self.0) as usize)
                .collect(),
        )
    }
}
#[derive(Debug, Copy, Clone)]
pub struct Collect<T, B = Vec<<T as Scan>::Output>>
where
    T: Scan,
    B: FromIterator<<T as Scan>::Output>,
{
    size: usize,
    _marker: PhantomData<fn() -> (T, B)>,
}
impl<T, B> Collect<T, B>
where
    T: Scan,
    B: FromIterator<<T as Scan>::Output>,
{
    pub fn new(size: usize) -> Self {
        Self {
            size,
            _marker: PhantomData,
        }
    }
}
impl<T, B> MarkedScan for Collect<T, B>
where
    T: Scan,
    B: FromIterator<<T as Scan>::Output>,
{
    type Output = B;
    fn mscan<I: ScanSource>(self, iter: &mut I) -> Option<Self::Output> {
        if self.size == 0 {
            iter.skip_whitespace();
        }
        repeat_with(|| <T as Scan>::scan(iter))
            .take(self.size)
            .collect()
    }
}
#[derive(Debug, Copy, Clone)]
pub struct SizedCollect<T, B = Vec<<T as Scan>::Output>>
where
    T: Scan,
    B: FromIterator<<T as Scan>::Output>,
{
    _marker: PhantomData<fn() -> (T, B)>,
}
impl<T, B> Scan for SizedCollect<T, B>
where
    T: Scan,
    B: FromIterator<<T as Scan>::Output>,
{
    type Output = B;
    fn scan<I: ScanSource>(iter: &mut I) -> Option<Self::Output> {
        let size = usize::scan(iter)?;
        if size == 0 {
            iter.skip_whitespace();
        }
        repeat_with(|| <T as Scan>::scan(iter)).take(size).collect()
    }
}
#[derive(Debug, Copy, Clone)]
pub struct Splitted<T, P>
where
    T: Scan,
{
    pat: P,
    _marker: PhantomData<fn() -> T>,
}
impl<T, P> Splitted<T, P>
where
    T: Scan,
{
    pub fn new(pat: P) -> Self {
        Self {
            pat,
            _marker: PhantomData,
        }
    }
}
impl<T> MarkedScan for Splitted<T, char>
where
    T: Scan,
{
    type Output = Vec<<T as Scan>::Output>;
    fn mscan<I: ScanSource>(self, iter: &mut I) -> Option<Self::Output> {
        let mut iter = Scanner::new_from_iter(iter.next_token()?.split(self.pat));
        Some(from_fn(|| <T as Scan>::scan(&mut iter)).collect())
    }
}
impl<T> MarkedScan for Splitted<T, &str>
where
    T: Scan,
{
    type Output = Vec<<T as Scan>::Output>;
    fn mscan<I: ScanSource>(self, iter: &mut I) -> Option<Self::Output> {
        let mut iter = Scanner::new_from_iter(iter.next_token()?.split(self.pat));
        Some(from_fn(|| <T as Scan>::scan(&mut iter)).collect())
    }
}
impl<T, F> MarkedScan for F
where
    F: Fn(&str) -> Option<T>,
{
    type Output = T;
    fn mscan<I: ScanSource>(self, iter: &mut I) -> Option<Self::Output> {
        self(iter.next_token()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::Xorshift;
    use std::array;

    #[test]
    fn test_scan_vec() {
        let mut scanner = Scanner::new("3 8 1 2 3 END");
        let values =
            scan_value!(scanner, [u32; scanner.scan::<usize>(); capacity scanner.scan::<usize>()]);
        assert_eq!(values, [1, 2, 3]);
        assert!(values.capacity() >= 8);
        assert_eq!(scanner.next_token(), Some("END"));

        let mut scanner = Scanner::new("3 1 2 3");
        let values = scan_value!(scanner, [u32; scanner.scan::<usize>()]);
        assert_eq!(values, [1, 2, 3]);

        let mut scanner = Scanner::new("1 2 3");
        let mut calls = 0;
        let values = scan_value!(
            {
                calls += 1;
                &mut scanner
            },
            [u32; 3]
        );
        assert_eq!(values, [1, 2, 3]);
        assert_eq!(calls, 3);

        let mut scanner = Scanner::new("1 2 3 4");
        let pairs = scan_value!(scanner, [(u32, u32); 2; capacity 4]);
        assert_eq!(pairs, [(1, 2), (3, 4)]);
        assert!(pairs.capacity() >= 4);

        let mut scanner = Scanner::new("1 2 3 4 5 6 END");
        let rows = scan_value!(scanner, [[usize; const 3]; 2; capacity 5]);
        assert_eq!(rows, [[1, 2, 3], [4, 5, 6]]);
        assert!(rows.capacity() >= 5);
        assert_eq!(scanner.next_token(), Some("END"));

        let mut scanner = Scanner::new("1 2 3 4 5 6 7 8 9 10 11 12 END");
        let long = scan_value!(
            scanner,
            [(u32, u32, u32, u32, u32, u32, u32, u32, u32, u32, u32, u32); 1]
        );
        assert_eq!(long[0].11, 12);
        assert_eq!(scanner.next_token(), Some("END"));
    }
    #[test]
    fn test_scan() {
        let mut rng = Xorshift::default();
        for _ in 0..1000 {
            let values: [usize; 10] = array::from_fn(|_| rng.random(1..=9));
            let text = format!(
                "{} {} {} {} {} {} {} {} {}.{} {} {}",
                values[0],
                values[1],
                values[2],
                char::from(b'a' + values[3] as u8),
                values[4],
                values[5],
                values[6],
                values[7],
                values[8],
                values[9],
                values[0],
                values[1]
            );
            let mut s = Scanner::new(&text);
            scan!(s, x, y: char, z: Usize1, a: @CharWithBase('a'), b: [usize; 2], c: (usize, @CharWithBase('0')), d: @Splitted::<usize, _>::new('.'), e: [usize; const 2]);
            assert_eq!(x, values[0]);
            assert_eq!(y, char::from(b'0' + values[1] as u8));
            assert_eq!(z, values[2] - 1);
            assert_eq!(a, values[3]);
            assert_eq!(b, values[4..6]);
            assert_eq!(c, (values[6], values[7]));
            assert_eq!(d, values[8..10]);
            assert_eq!(e, [values[0], values[1]]);
            let text = format!("{}{} {}{}", values[0], values[1], values[2], values[3]);
            scan!(src = &text, c: Vec<usize> = CharsWithBase('0'), d: [Vec<usize> = CharsWithBase('0'); 1]);
            assert_eq!(c, values[..2]);
            assert_eq!(d, vec![values[2..4].to_vec()]);
            let text = rng.random(0..=usize::MAX).to_string();
            let expected: usize = text.parse().unwrap();
            scan!(src = &text, x);
            assert_eq!(x, expected);
            assert_eq!(scan_value!(src = &text, usize), expected);
            scan!(iter = text.split_ascii_whitespace(), x);
            assert_eq!(x, expected);
            assert_eq!(
                scan_value!(iter = text.split_ascii_whitespace(), usize),
                expected
            );
        }
    }

    #[test]
    fn test_define_enum_scan() {
        define_enum_scan! {
            enum Query: u8 {
                0 => Noop,
                1 => Args { i: Usize1, s: char },
                9 => Complex { n: usize, c: [(usize, Vec<usize> = CharsWithBase('a')); n] },
            }
        }
        let mut rng = Xorshift::default();
        for _ in 0..1000 {
            let tag = rng.random(0..3);
            let n = rng.random(0..=16);
            let i = rng.random(1..=1000usize);
            let ch = char::from(rng.random(b'a'..=b'z'));
            let rows: Vec<_> = (0..n)
                .map(|_| {
                    let len = rng.random(1..=10);
                    (
                        rng.random(0..=100usize),
                        rng.random_iter(0..26usize).take(len).collect::<Vec<_>>(),
                    )
                })
                .collect();
            let text = match tag {
                0 => "0".to_owned(),
                1 => format!("1 {i} {ch}"),
                _ => format!(
                    "9 {n} {}",
                    rows.iter()
                        .map(|(a, b)| format!(
                            "{} {}",
                            a,
                            b.iter()
                                .map(|&c| char::from(b'a' + c as u8))
                                .collect::<String>()
                        ))
                        .collect::<Vec<_>>()
                        .join(" ")
                ),
            };
            let mut s = Scanner::new(&text);
            match (tag, s.scan::<Query>()) {
                (0, Query::Noop) => {}
                (1, Query::Args { i: actual, s }) => {
                    assert_eq!(actual, i - 1);
                    assert_eq!(s, ch);
                }
                (2, Query::Complex { n: actual, c }) => {
                    assert_eq!(actual, n);
                    assert_eq!(c, rows);
                }
                _ => panic!("unexpected query: {text}"),
            }
        }
        define_enum_scan! {
            enum Row: u32 {
                0 => Fields { values: (u32, u32, u32, u32, u32, u32, u32, u32, u32, u32, u32, u32) }
            }
        }
        let mut source = Scanner::new("0 1 2 3 4 5 6 7 8 9 10 11 12");
        let Row::Fields { values } = source.scan::<Row>();
        assert_eq!(Row::LAYOUT.u32_token_bounds(), Some((13, 13)));
        assert_eq!((values.0, values.11), (1, 12));
    }

    #[test]
    fn test_define_struct_scan() {
        define_struct_scan! {
            struct Item {
                name: String,
                #[when(name == "at")] position: Usize1,
            }
        }
        let mut scanner = Scanner::new("skip at 7 end");
        let values = scanner.scan_vec::<Item>(2, 2);
        assert_eq!(Item::LAYOUT.u32_token_bounds(), None);
        assert_eq!((values[0].name.as_str(), values[0].position), ("skip", 0));
        assert_eq!((values[1].name.as_str(), values[1].position), ("at", 6));
        assert_eq!(scanner.next_token(), Some("end"));
    }

    #[test]
    fn test_typed_source_vectors() {
        struct Indices(std::ops::Range<usize>);
        impl ScanSource for Indices {
            fn next_token(&mut self) -> Option<&str> {
                None
            }
            fn read_usize(&mut self) -> Option<usize> {
                self.0.next()
            }
        }
        let mut indices = Indices(0..7);
        assert_eq!(scan_value!(indices, [usize; 2]), [0, 1]);
        assert_eq!(scan_value!(indices, [(usize, usize); 1]), [(2, 3)]);
        assert_eq!(scan_value!(indices, [[usize; const 3]; 1]), [[4, 5, 6]]);
    }
}
