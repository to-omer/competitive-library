use competitive::prelude::*;
use competitive::string::SuffixArray;

#[verify::library_checker("suffixarray", include("SuffixArray"), huge_pages)]
pub fn suffixarray(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(s: Bytes);
    let sa = SuffixArray::from_bytes(&s).into_inner();
    pp!(@words sa[1..]);
}
