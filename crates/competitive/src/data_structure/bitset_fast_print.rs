use super::{BitSet, FastOutput, FastPrint};
use std::{fmt::Write as _, io::Write};

impl FastPrint for BitSet {
    fn fast_print<W: Write>(&self, writer: &mut FastOutput<W>) {
        write!(writer, "{self}").expect("io error");
    }
}
