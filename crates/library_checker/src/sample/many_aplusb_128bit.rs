use competitive::prelude::*;

#[verify::library_checker("many_aplusb_128bit")]
pub fn many_aplusb_128bit(reader: impl Read, writer: impl Write) {
    prepare_io!(buffered; reader, writer);
    sc!(t, pairs: [(i128, i128); iter t]);
    for (a, b) in pairs {
        pp!(a + b);
    }
}
