use super::FastOutput;
use std::{fmt::Write as _, io::Write};

pub trait FastPrint {
    fn fast_print<W: Write>(&self, writer: &mut FastOutput<W>);

    /// Writes whitespace-delimited values, including a space after the last value.
    fn fast_print_words<W: Write>(values: &[Self], writer: &mut FastOutput<W>)
    where
        Self: Sized,
    {
        for value in values {
            value.fast_print(writer);
            writer.byte(b' ');
        }
    }
}

impl FastPrint for () {
    #[inline]
    fn fast_print<W: Write>(&self, _writer: &mut FastOutput<W>) {}
}

macro_rules! impl_fast_print_integer {
    ($($ty:ident $(=> $words:ident)?),*) => {$(
        impl FastPrint for $ty {
            #[inline(always)]
            fn fast_print<W: Write>(&self, writer: &mut FastOutput<W>) {
                writer.$ty(*self);
            }
            $(fn fast_print_words<W: Write>(values: &[Self], writer: &mut FastOutput<W>) {
                writer.$words(values);
            })?
        }
    )*};
}
impl_fast_print_integer!(u8, u16, u32 => words_u32, u64 => words_u64, u128, usize => words_usize, i8, i16, i32 => words_i32, i64, i128, isize);

impl FastPrint for str {
    #[inline]
    fn fast_print<W: Write>(&self, writer: &mut FastOutput<W>) {
        writer.bytes(self.as_bytes());
    }
}
impl FastPrint for String {
    #[inline]
    fn fast_print<W: Write>(&self, writer: &mut FastOutput<W>) {
        self.as_str().fast_print(writer);
    }
}
impl FastPrint for char {
    #[inline(always)]
    fn fast_print<W: Write>(&self, writer: &mut FastOutput<W>) {
        if self.is_ascii() {
            writer.byte(*self as u8);
        } else {
            writer.bytes(self.encode_utf8(&mut [0; 4]).as_bytes());
        }
    }
}
impl<T: FastPrint + ?Sized> FastPrint for &T {
    #[inline]
    fn fast_print<W: Write>(&self, writer: &mut FastOutput<W>) {
        T::fast_print(self, writer);
    }
}
macro_rules! impl_fast_print_display {
    ($($ty:ty)*) => {$(
        impl FastPrint for $ty {
            fn fast_print<W: Write>(&self, writer: &mut FastOutput<W>) {
                write!(writer, "{}", self).expect("io error");
            }
        }
    )*};
}
impl_fast_print_display!(bool f32 f64);

pub trait FastIterPrint {
    fn fast_iter_print<W: Write, S: FastPrint>(
        self,
        writer: &mut FastOutput<W>,
        sep: S,
        is_head: bool,
    );
}
macro_rules! impl_fast_iter_print_tuple {
    (@impl) => {
        impl FastIterPrint for () {
            #[inline]
            fn fast_iter_print<W: Write, S: FastPrint>(self, _writer: &mut FastOutput<W>, _sep: S, _is_head: bool) {}
        }
    };
    (@impl $T:ident $v:ident $($U:ident $u:ident)*) => {
        impl<$T: FastPrint, $($U: FastPrint),*> FastIterPrint for ($T, $($U,)*) {
            #[inline]
            fn fast_iter_print<W: Write, S: FastPrint>(self, writer: &mut FastOutput<W>, sep: S, is_head: bool) {
                let ($v, $($u,)*) = self;
                if !is_head { sep.fast_print(writer); }
                $v.fast_print(writer);
                $(
                    sep.fast_print(writer);
                    $u.fast_print(writer);
                )*
            }
        }
    };
    (@inner [$($T:ident $v:ident)*] $U:ident $u:ident $($Rest:tt)*) => {
        impl_fast_iter_print_tuple!(@impl $($T $v)*);
        impl_fast_iter_print_tuple!(@inner [$($T $v)* $U $u] $($Rest)*);
    };
    (@inner [$($T:ident $v:ident)*]) => { impl_fast_iter_print_tuple!(@impl $($T $v)*); };
    ($($t:tt)*) => { impl_fast_iter_print_tuple!(@inner [] $($t)*); };
}
impl_fast_iter_print_tuple!(A a B b C c D d E e F f G g H h I i J j K k);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{iter_print, tools::Xorshift};

    #[test]
    fn test_fast_print_boundaries() {
        let mut rng = Xorshift::default();
        let mut values = vec![
            0,
            1,
            u64::MAX as u128,
            u64::MAX as u128 + 1,
            u128::MAX,
            i128::MAX as u128,
            1u128 << 127,
        ];
        for _ in 0..512 {
            values.push((rng.rand64() as u128) << 64 | rng.rand64() as u128);
        }
        let mut chars: Vec<_> = (0..=127).filter_map(char::from_u32).collect();
        chars.extend([
            '\u{80}',
            '\u{7ff}',
            '\u{800}',
            '\u{ffff}',
            '\u{10000}',
            '\u{10ffff}',
        ]);
        chars.extend((0..512).filter_map(|_| char::from_u32((rng.rand64() % 0x110000) as u32)));
        let mut expected = Vec::new();
        for &x in &values {
            writeln!(
                expected,
                "{} {} {} {} éあ",
                x, x as i128, x as usize, x as isize
            )
            .unwrap();
        }
        for &ch in &chars {
            writeln!(expected, "{ch}").unwrap();
        }
        for capacity in [0, 31, 32, 33, 63, 64, 127, 256] {
            let mut buf = Vec::new();
            {
                let mut writer = FastOutput::with_capacity(capacity, &mut buf);
                for &x in &values {
                    iter_print!(fast; writer, x, x as i128, x as usize, x as isize, "éあ");
                }
                for &ch in &chars {
                    iter_print!(fast; writer, ch);
                }
                writer.flush();
            }
            assert_eq!(buf, expected, "capacity={capacity}");
        }
    }

    #[test]
    fn test_word_values() {
        use crate::num::montgomery::MInt998244353 as M;
        let widths: Vec<_> = (0..10)
            .flat_map(|e| {
                let p = 10i32.pow(e);
                [1 - p, -p, -p - 1, p]
            })
            .chain([i32::MIN])
            .collect();
        let mut sparse = [0; 129];
        sparse[0] = i32::MIN;
        for pattern in [
            &[i32::MIN, 0, i32::MAX, -1][..],
            &widths,
            &sparse,
            &[1, 999_999_999],
            &[7],
            &[i32::MAX],
            &[0],
        ] {
            let values: Vec<_> = pattern.iter().copied().cycle().take(2049).collect();
            let modular: Vec<_> = values.iter().map(|&v| M::new(v.unsigned_abs())).collect();
            for n in [7, 8, 9, 31, 32, 33, 1023, 1024, 1025, values.len()] {
                for capacity in [0, 92, 95, 96, 97, 4096] {
                    let mut bytes = Vec::new();
                    {
                        let mut writer = FastOutput::with_capacity(capacity, &mut bytes);
                        writer.words(&values[..n]);
                        writer.words(&modular[..n]);
                    }
                    let mut words = std::str::from_utf8(&bytes)
                        .unwrap()
                        .split_ascii_whitespace();
                    assert!(
                        words
                            .by_ref()
                            .take(n)
                            .map(|x| x.parse::<i32>().unwrap())
                            .eq(values[..n].iter().copied())
                    );
                    assert!(
                        words
                            .map(|x| x.parse::<u32>().unwrap())
                            .eq(modular[..n].iter().map(|v| v.inner()))
                    );
                }
            }
        }
    }

    #[test]
    fn test_wide_word_values() {
        let values: Vec<_> = (0..2052)
            .map(|i| match i {
                1023 | 1024 | 2048 => u64::MAX,
                2049 => u64::from(u32::MAX) + 1,
                2050 => u64::from(u32::MAX),
                _ => i,
            })
            .collect();
        let mut bytes = Vec::new();
        {
            let mut writer = FastOutput::with_capacity(96, &mut bytes);
            writer.words(&values);
            writer.words_iter(values.iter().map(|&x| x as usize));
            writer.sized_words(&values);
        }
        let expected = values
            .iter()
            .copied()
            .chain(values.iter().map(|&x| x as usize as u64))
            .chain(std::iter::once(values.len() as u64))
            .chain(values.iter().copied());
        assert!(
            std::str::from_utf8(&bytes)
                .unwrap()
                .split_ascii_whitespace()
                .map(|word| word.parse::<u64>().unwrap())
                .eq(expected)
        );
    }
}
