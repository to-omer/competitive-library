use competitive::prelude::*;
use competitive::string::PrefixSubstringLcs;

#[verify::library_checker("prefix_substring_lcs", include("PrefixSubstringLcs"), huge_pages)]
pub fn prefix_substring_lcs(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(q: usize, s: Bytes, t: Bytes);
    let lcs = PrefixSubstringLcs::new(&s, &t);
    sc!(queries: [[BoundedInt<usize, 1000>; const 3]; iter q]);
    for [a, b, c] in queries {
        pp!(lcs.query(a, b, c));
    }
}
