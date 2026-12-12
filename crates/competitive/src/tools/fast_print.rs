use super::FastOutput;
use std::{borrow::Borrow, fmt::Write as _, io::Write};

pub trait FastPrint {
    fn fast_print<W: Write>(&self, writer: &mut FastOutput<W>);

    /// Writes `sep`-delimited values, optionally keeping `sep` after the last value.
    fn fast_print_words<W: Write>(
        values: &[Self],
        writer: &mut FastOutput<W>,
        sep: u8,
        trailing: bool,
    ) where
        Self: Sized,
    {
        print_sep_iter(values.iter(), writer, sep, true, |v, w| v.fast_print(w));
        if trailing && !values.is_empty() {
            writer.byte(sep);
        }
    }

    fn fast_print_iter<W: Write>(
        iter: impl Iterator<Item = impl Borrow<Self>>,
        writer: &mut FastOutput<W>,
        sep: u8,
        is_head: bool,
    ) {
        print_sep_iter(iter, writer, sep, is_head, |v, w| v.borrow().fast_print(w));
    }
}

impl FastPrint for () {
    #[inline]
    fn fast_print<W: Write>(&self, _writer: &mut FastOutput<W>) {}
}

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
    #[inline]
    fn fast_print_iter<W: Write>(
        iter: impl Iterator<Item = impl Borrow<Self>>,
        writer: &mut FastOutput<W>,
        sep: u8,
        is_head: bool,
    ) {
        T::fast_print_iter(iter.map(|v| *v.borrow()), writer, sep, is_head);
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

fn print_sep_iter<T, W: Write>(
    mut iter: impl Iterator<Item = T>,
    writer: &mut FastOutput<W>,
    sep: u8,
    is_head: bool,
    mut print: impl FnMut(&T, &mut FastOutput<W>),
) {
    if let Some(first) = iter.next() {
        if !is_head {
            writer.byte(sep);
        }
        print(&first, writer);
        drop(first);
        for item in iter {
            writer.byte(sep);
            print(&item, writer);
        }
    }
}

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
        let base = 10u128.pow(19);
        for x in [
            base,
            base * base,
            2 * base * base,
            3 * base * base,
            base << 64,
        ] {
            values.extend([x - 1, x, x + 1]);
        }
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
            iter_print!(fast; writer, @it values.iter().map(|&x| x as usize), !);
            writer.byte(b' ');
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
