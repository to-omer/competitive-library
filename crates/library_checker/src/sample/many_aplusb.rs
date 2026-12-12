use competitive::prelude::*;

#[verify::library_checker("many_aplusb")]
pub fn many_aplusb(reader: impl Read, writer: impl Write) {
    prepare_io!(buffered; reader, writer);
    sc!(t, pairs: [(usize, usize); iter t]);
    for (a, b) in pairs {
        pp!(a + b);
    }
}
