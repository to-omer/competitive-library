use competitive::prelude::*;
use competitive::string::wildcard_pattern_matching as wildcard_pattern_matching_library;

#[verify::library_checker(
    "wildcard_pattern_matching",
    include("wildcard_pattern_matching"),
    huge_pages
)]
pub fn wildcard_pattern_matching(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(mut s: Bytes, mut t: Bytes);
    for bytes in [&mut s, &mut t] {
        for c in bytes {
            *c = if *c == b'*' { b'?' } else { *c };
        }
    }
    let ans = wildcard_pattern_matching_library(&t, &s);
    pp!(@ns @bw (b'0' ans));
}
