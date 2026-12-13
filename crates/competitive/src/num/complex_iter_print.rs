use super::{Complex, IterPrint};

impl<T> IterPrint for Complex<T>
where
    T: std::fmt::Display,
{
    fn iter_print<W, S>(self, writer: &mut W, sep: S, is_head: bool) -> std::io::Result<()>
    where
        W: std::io::Write,
        S: std::fmt::Display,
    {
        (self.re, self.im).iter_print(writer, sep, is_head)
    }
}
