use competitive::prelude::*;
use competitive::string::lyndon_factorization as lyndon_factorization_library;

#[verify::library_checker("lyndon_factorization", include("lyndon_factorization"), huge_pages)]
pub fn lyndon_factorization(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(s: &str);
    pp!(@it lyndon_factorization_library(s.as_bytes()).map(|x| x as u32));
}
