use competitive::prelude::*;
use competitive::string::manacher;

#[verify::library_checker("enumerate_palindromes", include("manacher"), huge_pages)]
pub fn enumerate_palindromes(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(s: Bytes);
    pp!(@words manacher(&s));
}
