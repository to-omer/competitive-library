use super::{Complex, FastIterPrint, FastOutput, FastPrint};

impl<T> FastIterPrint for Complex<T>
where
    T: FastPrint,
{
    #[inline]
    fn fast_iter_print<W: std::io::Write, S: FastPrint>(
        self,
        writer: &mut FastOutput<W>,
        sep: S,
        is_head: bool,
    ) {
        (self.re, self.im).fast_iter_print(writer, sep, is_head)
    }
}
