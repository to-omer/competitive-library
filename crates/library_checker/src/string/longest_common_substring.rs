use competitive::prelude::*;
use competitive::string::longest_common_substring_from_bytes;

#[verify::library_checker(
    "longest_common_substring",
    include("longest_common_substring"),
    huge_pages
)]
pub fn longest_common_substring(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(s: Bytes, t: &str);
    let (a, b) = longest_common_substring_from_bytes(&s, t.as_bytes());
    pp!(a.start, a.end, b.start, b.end);
}
